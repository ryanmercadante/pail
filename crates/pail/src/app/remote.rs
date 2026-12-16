//! One optional SSH source. A setup test is provisional until the user saves it.
use super::*;
use pail_core::{
    cli::ssh::{self, Error},
    source::Snapshot,
};
use std::time::SystemTime;

mod view;
pub(super) use view::{details, empty, page};

// Keep the original preference key so an existing SSH connection survives the rename.
const PREF: &str = "remote_mac";
pub(super) type Result<T = Vec<Sandbox>> = std::result::Result<T, Error>;

/// Keep the completion time even if the user waits before clicking Connect.
struct InventoryRead {
    rows: Vec<Sandbox>,
    finished: SystemTime,
}

fn read(list: fn(&str) -> Result, alias: &str) -> Result<InventoryRead> {
    let rows = list(alias)?;
    Ok(InventoryRead {
        rows,
        finished: SystemTime::now(),
    })
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
pub(super) struct Config {
    pub name: String,
    pub alias: String,
}

impl Config {
    fn valid_name(&self) -> bool {
        !self.name.is_empty()
            && self.name.chars().count() <= 22
            && !self.name.contains(char::is_control)
    }

    fn valid(&self) -> bool {
        self.valid_name() && ssh::valid_alias(&self.alias)
    }
}

#[derive(Default)]
struct Form {
    name: TextEdit,
    alias: TextEdit,
    testing: bool,
    tested: Option<Result<InventoryRead>>,
    forgetting: bool,
    save_error: bool,
}

impl Form {
    fn config(&self) -> Config {
        Config {
            name: self.name.text.trim().into(),
            alias: self.alias.text.trim().into(),
        }
    }
}

#[derive(Default)]
pub(super) struct Remote {
    pub config: Option<Config>,
    pub snapshot: Snapshot,
    pub loading: bool,
    pub error: Option<Error>,
    requests: Seq,
    tests: Seq,
    form: Form,
}

impl Remote {
    pub(super) fn saved(prefs: &Prefs) -> Self {
        let mut remote = Self {
            config: prefs.get::<Config>(PREF).filter(Config::valid),
            ..Self::default()
        };
        remote.reset_form();
        remote
    }

    pub(super) fn reset_form(&mut self) {
        self.tests.next();
        self.form = Form {
            name: TextEdit::new(self.config.as_ref().map_or("Dev server", |c| &c.name)),
            alias: TextEdit::new(self.config.as_ref().map_or("", |c| &c.alias)),
            ..Default::default()
        };
    }

    fn can_save(&self) -> bool {
        let config = self.form.config();
        config.valid()
            && !self.form.testing
            && (matches!(self.form.tested, Some(Ok(_)))
                || self.form.tested.is_none()
                    && self
                        .config
                        .as_ref()
                        .is_some_and(|c| c.alias == config.alias && c.name != config.name))
    }
}

pub(super) fn load(s: &mut State) {
    let Some(config) = &s.remote.config else {
        return;
    };
    if s.remote.loading {
        return;
    }
    let alias = config.alias.clone();
    let list = s.backend.list_remote;
    let attempt = s.remote.requests.next();
    s.remote.loading = true;
    if in_background(
        s,
        "SSH inventory",
        move || (attempt, read(list, &alias)),
        |s, (attempt, result), _| {
            if attempt == s.remote.requests.current() {
                record(s, result);
            }
        },
    )
    .is_err()
    {
        record(s, Err(Error::Offline));
    }
}

fn record(s: &mut State, result: Result<InventoryRead>) {
    s.remote.loading = false;
    s.remote.error = result.as_ref().err().copied();
    match result {
        Ok(read) => s.remote.snapshot.record(Ok(read.rows), read.finished),
        Err(error) => {
            if matches!(error, Error::HostKey | Error::Denied | Error::SignedOut) {
                s.remote.snapshot = Snapshot::default();
            }
            s.remote.snapshot.error = Some(error.message().into());
        }
    }
    reconcile_source(s, Source::Remote);
}

fn test(s: &mut State) {
    let alias = s.remote.form.config().alias;
    if s.remote.form.testing || !ssh::valid_alias(&alias) {
        return;
    }
    // A test of the saved alias is a refresh. Don't retain a separate, older
    // result that Save could apply after access has been revoked.
    if s.remote.config.as_ref().is_some_and(|c| c.alias == alias) {
        load(s);
        return;
    }
    let attempt = s.remote.tests.next();
    s.remote.form.testing = true;
    s.remote.form.tested = None;
    let list = s.backend.list_remote;
    if in_background(
        s,
        "Test SSH connection",
        move || (attempt, read(list, &alias)),
        |s, (attempt, result), _| {
            if attempt == s.remote.tests.current() {
                s.remote.form.testing = false;
                s.remote.form.tested = Some(result);
            }
        },
    )
    .is_err()
    {
        s.remote.form.testing = false;
        s.remote.form.tested = Some(Err(Error::Offline));
    }
}

fn save(s: &mut State) {
    if !s.remote.can_save() {
        return;
    }
    let config = s.remote.form.config();
    if s.prefs.set(PREF, &config).is_err() {
        s.remote.form.save_error = true;
        return;
    }
    let changed = s
        .remote
        .config
        .as_ref()
        .is_none_or(|c| c.alias != config.alias);
    if changed {
        clear(s);
    }
    s.remote.config = Some(config);
    if let Some(Ok(read)) = s.remote.form.tested.take() {
        s.remote.requests.next();
        record(s, Ok(read));
    }
    if let Some(d) = s.draft_mut()
        && d.destination.is_none()
    {
        d.destination = Some(Source::Mac);
    }
    close_settings(s);
}

fn forget(s: &mut State) {
    if s.prefs.remove(PREF).is_err() {
        s.remote.form.save_error = true;
        return;
    }
    s.remote.config = None;
    clear(s);
    close_settings(s);
}

fn clear(s: &mut State) {
    s.remote.requests.next();
    s.remote.snapshot = Snapshot::default();
    s.remote.error = None;
    s.remote.loading = false;
    if matches!(s.selected, Some(Selection::Remote(_))) {
        s.lose_selection();
    }
    if !s.combined() || s.filters.source == Some(Source::Remote) {
        s.filters = Filters::default();
    }
    let destination = s.combined().then_some(Source::Mac);
    if let Some(d) = s.draft_mut()
        && d.destination == Some(Source::Remote)
    {
        d.destination = destination;
    }
}

pub(super) fn manage(s: &mut State, tx: &mut Tx) {
    s.settings_page = Page::Remote;
    open_settings(s, tx);
}
