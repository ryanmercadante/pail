//! The app: its state, what each action does to it, and the window and menus that show it. Each
//! file here holds one area's handlers; they share [`State`], which lives here so all of them can
//! reach its fields. `ui` draws, and `cli` runs `sbx`, `rex` and Terminal.

mod about;
mod account;
mod actions;
mod cloud;
mod create;
mod filters;
mod latest;
mod listing;
mod menu;
mod network;
mod policy_log;
mod port;
mod preferences;
mod remote;
mod scenes;
mod sources;
#[cfg(test)]
mod tests;
mod view;

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rune::machine::{Attempt, Seq};
use rune::prefs::Prefs;
use rune::{
    AboutPanel, AppHandle, AppSpec, Chrome, Cx, El, FileDialogOptions, Key, KeyEvent, MenuItem,
    Mods, TextEdit, Tx, WakeKey, col, row, text,
};
use rune_kit::shell::{PaneState, Sidebar, SplitView};
use rune_kit::{IconButton, IconButtonVariant, Kit};

use crate::ui::{
    accounts, blocked, detail, harbor, inventory, new_sandbox, ports, remove, settings, setup,
    shortcuts, status,
};
use accounts::Accounts;
use inventory::{Inventory, Source, Trouble};
use new_sandbox::Draft;
use pail_core::agent::{Agent, Service};
use pail_core::cli::host::{self, Host};
use pail_core::cli::{git, rex, sbx, session};
use pail_core::env_file;
use pail_core::policy;
use pail_core::sandbox::{self, Port, Request, Sandbox};
use pail_core::source::{DockerCloud, Local, SandboxSource};
use rex::Rex;
use sbx::Cli;
use settings::{OpenIn, Page, Scheme};

use about::*;
use account::*;
use actions::*;
use create::*;
use latest::Latest;
use listing::*;
use policy_log::*;
use port::*;
use preferences::*;
#[cfg(test)]
use scenes::*;
use sources::*;
use view::*;

/// The blocking `sbx` calls, run off the UI thread: the real ones, or stand-ins in tests.
#[derive(Clone, Copy)]
struct Backend {
    check: fn() -> Cli,
    list: fn(&Path) -> Result<Vec<Sandbox>, String>,
    list_remote: fn(&str) -> remote::Result,
    list_cloud: fn(&Path) -> Result<Vec<Sandbox>, String>,
    /// `sbx create`, for the request.
    create: fn(&Path, &Request) -> Result<(), String>,
    /// Whether a folder is a Git repository, which clone mode needs.
    is_repo: fn(&Path) -> bool,
    /// Reads an env file for what it sets, or what sbx would refuse in it.
    env_file: fn(&Path) -> Result<env_file::Summary, String>,
    /// This Mac's CPUs and memory.
    host: fn() -> Host,
    /// `sbx stop`.
    stop: fn(&Path, &str) -> Result<(), String>,
    /// `sbx rm`.
    remove: fn(&Path, &str) -> Result<(), String>,
    /// `sbx port ls`, for one sandbox.
    ports: fn(&Path, &str) -> Result<Vec<Port>, String>,
    /// `sbx policy log`, for one sandbox.
    policy_log: fn(&Path, &str) -> Result<policy::Log, String>,
    /// `sbx policy check network`, for one sandbox and host.
    policy_check: fn(&Path, &str, &str) -> Result<policy::Check, String>,
    /// `sbx policy allow network`, for a host, for one sandbox or every one.
    allow_host: fn(&Path, &str, &str, policy::Scope) -> Result<(), String>,
    /// `sbx port publish`, for one sandbox and spec.
    publish: fn(&Path, &str, &str) -> Result<(), String>,
    /// `sbx port unpublish`, for one of its ports.
    unpublish: fn(&Path, &str, &Port) -> Result<(), String>,
    /// How each service's account every sandbox uses is stored.
    accounts: fn(&Path) -> Result<sbx::Accounts, String>,
    /// Saves a service's API key for every sandbox.
    save_key: fn(&Path, Service, &str) -> Result<(), String>,
    /// Removes a service's account.
    remove_account: fn(&Path, Service) -> Result<(), String>,
    /// Rex, when it's installed.
    find_rex: fn() -> Option<Rex>,
    /// Closes a stopped sandbox's Rex session, by its ID, once its tabs have closed.
    close_rex_session: fn(&Path, &str) -> Result<(), String>,
    /// Where settings are kept.
    prefs: fn() -> Prefs,
    /// The license and notices the app carries.
    documents: fn() -> Documents,
}

const SBX: Backend = Backend {
    check: sbx::check,
    list: |path| Local { sbx: path }.list(),
    list_remote: |alias| pail_core::cli::ssh::RemoteHost::new(alias)?.inventory(),
    list_cloud: |path| DockerCloud { sbx: path }.list(),
    create: sbx::create,
    is_repo: git::is_repo,
    env_file: env_file::check,
    host: host::find,
    stop: sbx::stop,
    remove: sbx::remove,
    ports: sbx::ports,
    policy_log: sbx::policy_log,
    policy_check: sbx::policy_check,
    allow_host: sbx::allow_host,
    publish: sbx::publish,
    unpublish: sbx::unpublish,
    accounts: sbx::accounts,
    save_key: sbx::save_key,
    remove_account: sbx::remove_account,
    find_rex: rex::find,
    close_rex_session: rex::close_if_empty,
    prefs: settings::open_prefs,
    documents: Documents::find,
};

struct State {
    /// Kept in points, so resizing the window leaves the sidebar's width alone.
    sidebar: PaneState,
    search: TextEdit,
    hosts_collapsed: bool,
    selected: Option<Selection>,
    /// A vanished external row leaves the detail card empty until user input.
    selection_lost: bool,
    filters: Filters,
    cli: Cli,
    inventory: Inventory,
    local_updated: Option<jiff::Timestamp>,
    remote: remote::Remote,
    cloud: cloud::Cloud,
    /// Fences background answers: only the latest check's or listing's answer lands, so a slow
    /// older `sbx ls` can't overwrite a newer one.
    checks: Seq,
    listings: Seq,
    /// The latest listing hasn't answered yet, so a timed refresh waits instead of piling up.
    listing: bool,
    /// Whether the window is in front, which sets how often the list refreshes itself.
    focused: bool,
    /// When, on the window's clock, the list next refreshes itself.
    next_poll: f64,
    /// Why refreshing a list already showing failed. The list stays up meanwhile.
    refresh_failed: Option<String>,
    /// Open in Terminal was just pressed: disabled until this time on the window's clock.
    opening_until: Option<f64>,
    /// The title of the job being opened, until Terminal's script is written or Rex answers,
    /// however long past the cooldown that is: Open stays disabled meanwhile, and Stop for its
    /// sandbox, which couldn't yet close the Rex session it's going into.
    launching: Option<String>,
    /// What was opened last was a shell, so Open Shell says Opening… rather than Open.
    opening_shell: bool,
    /// The sandbox the last Open in Terminal failed for, and why.
    open_failed: Option<(String, String)>,
    /// Sandboxes `sbx stop` is stopping.
    stopping: BTreeSet<String>,
    /// The sandbox whose last stop failed, and why.
    stop_failed: Option<(String, String)>,
    /// The published ports of a sandbox, the selected one unless it's just changed, as
    /// `sbx port ls` last said.
    ports: Latest<Vec<Port>>,
    /// The selected sandbox's blocked hosts, as `sbx policy log` and `sbx policy check` last said.
    blocked: Latest<Vec<policy::Blocked>>,
    /// The sandbox, and the host, sbx is adding an allow rule for. One at a time.
    allow_busy: Option<(String, String)>,
    /// The sandbox and host the last Allow failed for, and why.
    allow_error: Option<(String, String, String)>,
    /// The port being typed for the selected sandbox.
    port_entry: TextEdit,
    /// The sandbox a port is being published or unpublished for. One change at a time.
    port_busy: Option<String>,
    /// The sandbox whose last port change failed, and why.
    port_error: Option<(String, String)>,
    /// The Rex session each sandbox's agent was opened in since launch, by sandbox name. Stop closes
    /// only these: a session Pail didn't open, though it has the sandbox's name, isn't Pail's.
    rex_sessions: BTreeMap<String, String>,
    /// A sandbox `sbx create` just made. The form stays up until a listing started after the create
    /// answers, then it's selected.
    created: Option<String>,
    /// Where Open in Terminal writes its scripts.
    scripts: PathBuf,
    /// Pail's saved settings.
    prefs: Prefs,
    /// Which app Open uses, as chosen in Settings.
    open_in: OpenIn,
    /// Rex, when it's installed.
    rex: Option<Rex>,
    /// The dialog over the window, if any.
    modal: Modal,
    /// The page Settings shows, kept while Pail runs.
    settings_page: Page,
    /// Light, dark or as macOS is.
    scheme: Scheme,
    /// The accounts every sandbox's agents sign in with, as sbx last reported them.
    accounts: Accounts,
    account_checks: Seq,
    /// The API key being typed in Settings, and for which service, while it is. Dropped once it's
    /// handed to sbx.
    key_entry: Option<(Service, TextEdit)>,
    /// The service whose account is being saved or removed. One change at a time.
    account_busy: Option<Service>,
    /// Why the last change to an account failed, and which.
    account_error: Option<(Service, String)>,
    backend: Backend,
    /// Brings background answers back to the UI thread.
    handle: AppHandle<State>,
    /// What the menu bar last showed enabled, so it's only replaced when that changes.
    menu: Cell<Option<menu::Enabled>>,
    /// The license and notices Help opens.
    documents: Documents,
    /// This Mac's CPUs and memory, once found: zeros until then.
    host: Host,
}

/// The dialog over the window. There's only ever one, so one can't open over another, and each
/// keeps what it's showing until it closes.
// There's one, in `State`, so the variants' sizes don't matter.
#[allow(clippy::large_enum_variant)]
enum Modal {
    None,
    NewSandbox(Draft),
    /// A draft is kept here while setting up its agent account.
    Settings(Option<Draft>),
    Remove(remove::Removal),
    Publish,
    Unpublish(Port),
    Allow(String, policy::Scope),
}

impl Modal {
    fn is_open(&self) -> bool {
        !matches!(self, Modal::None)
    }

    /// Closes the dialog, except while it waits on sbx: a create or a removal under way.
    fn close(&mut self) {
        let waiting = match self {
            Modal::NewSandbox(draft) => draft.creating,
            Modal::Remove(removal) => removal.removing,
            _ => false,
        };
        if !waiting {
            *self = Modal::None
        }
    }
}

impl State {
    /// Open was just pressed: within its cooldown, or still opening.
    fn opening(&self) -> bool {
        self.opening_until.is_some() || self.launching.is_some()
    }

    /// The New Sandbox form, while it's up.
    fn draft(&self) -> Option<&Draft> {
        match &self.modal {
            Modal::NewSandbox(draft) => Some(draft),
            _ => None,
        }
    }

    fn draft_mut(&mut self) -> Option<&mut Draft> {
        match &mut self.modal {
            Modal::NewSandbox(draft) | Modal::Settings(Some(draft)) => Some(draft),
            _ => None,
        }
    }

    /// Remove's confirmation, while it's up.
    fn removal(&self) -> Option<&remove::Removal> {
        match &self.modal {
            Modal::Remove(removal) => Some(removal),
            _ => None,
        }
    }

    fn removal_mut(&mut self) -> Option<&mut remove::Removal> {
        match &mut self.modal {
            Modal::Remove(removal) => Some(removal),
            _ => None,
        }
    }

    fn settings_open(&self) -> bool {
        matches!(self.modal, Modal::Settings(_))
    }
}

/// The sandboxes to list: none until `sbx ls` answers.
fn rows(s: &State) -> &[Sandbox] {
    s.inventory.sandboxes()
}

/// Runs `work` on a task thread and applies its answer with `apply` back on the UI thread.
fn in_background<T: Send + 'static>(
    s: &State,
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
    apply: fn(&mut State, T, &mut Tx),
) -> Result<(), String> {
    let handle = s.handle.clone();
    rune::task::spawn(name, move || {
        let answer = work();
        handle.update(move |s, tx| apply(s, answer, tx));
    })
    .map_err(|e| format!("Couldn't start a background task: {e}"))
}

/// The app Open uses: the one chosen in Settings, or Terminal when that's Rex and Rex has gone.
fn open_in(s: &State) -> OpenIn {
    if s.rex.is_some() {
        s.open_in
    } else {
        OpenIn::Terminal
    }
}

/// Asks sbx for what the selected sandbox's card shows that `sbx ls` doesn't: its ports and its
/// blocked hosts, in place of any listings still out, as on selecting it.
fn start_card(s: &mut State) {
    start_ports(s);
    start_blocked(s);
}

/// [`start_card`] after each listing of the sandboxes, except for listings still out.
fn refresh_card(s: &mut State) {
    refresh_ports(s);
    refresh_blocked(s);
}

/// Local actions only. An external selection cannot resolve to a local sandbox.
fn selected(s: &State) -> Option<&Sandbox> {
    s.local_name()
        .and_then(|name| rows(s).iter().find(|r| r.name == name))
}

/// Runs Pail.
pub(crate) fn run() {
    app().run();
}

/// The whole app, shared by `run` and the headless tests so both run the same spec.
fn app() -> rune::App<State> {
    app_with(SBX)
}

/// The app with `backend` standing in for `sbx`.
fn app_with(backend: Backend) -> rune::App<State> {
    let spec = AppSpec {
        min_size: Some(MIN_WINDOW),
        on_key: Some(on_key),
        poll: Some(poll),
        // Starting states for headless snapshots: `cargo run -- --snap out.png --scene ready`.
        scenes: scenes::SCENES,
        // `App::init` below builds the state, since it needs the app's handle.
        ..AppSpec::new(
            "Pail",
            (900.0, 664.0),
            || unreachable!("App::init builds the state"),
            view,
        )
    };
    // Content runs under the title bar; the traffic lights sit in the sidebar's top-left corner.
    let chrome = Chrome {
        full_size_content: true,
        traffic_lights: Some((16.0, 17.0)),
        drag_regions: true,
    };
    let app = rune::App::new(spec).chrome(chrome);
    let (handle, ready) = (app.handle(), app.handle());
    let app = app
        .init(move || {
            let (prefs, rex) = ((backend.prefs)(), (backend.find_rex)());
            let scheme = Scheme::saved(&prefs);
            handle.set_color_scheme(scheme.native());
            State {
                sidebar: PaneState::new(SIDEBAR_DEFAULT).range(SIDEBAR_MIN, SIDEBAR_MAX),
                search: TextEdit::default(),
                hosts_collapsed: false,
                selected: None,
                selection_lost: false,
                filters: Filters::default(),
                cli: Cli::Checking,
                inventory: Inventory::Loading,
                local_updated: None,
                remote: remote::Remote::saved(&prefs),
                cloud: cloud::Cloud::saved(&prefs),
                checks: Seq::default(),
                listings: Seq::default(),
                listing: false,
                focused: true,
                next_poll: 0.0,
                refresh_failed: None,
                opening_until: None,
                launching: None,
                opening_shell: false,
                open_failed: None,
                stopping: BTreeSet::new(),
                stop_failed: None,
                ports: Latest::default(),
                blocked: Latest::default(),
                allow_busy: None,
                allow_error: None,
                port_entry: TextEdit::default(),
                port_busy: None,
                port_error: None,
                rex_sessions: BTreeMap::new(),
                created: None,
                scripts: session::scripts_dir(),
                open_in: OpenIn::saved(&prefs, rex.is_some()),
                prefs,
                rex,
                modal: Modal::None,
                settings_page: Page::default(),
                scheme,
                accounts: Accounts::Checking,
                account_checks: Seq::default(),
                key_entry: None,
                account_busy: None,
                account_error: None,
                backend,
                handle,
                menu: Cell::new(None),
                documents: (backend.documents)(),
                host: Host::default(),
            }
        })
        // The first check starts once the window is up, so launch never waits on it.
        .on_ready(move |_| {
            ready.update(|s, _| {
                start_check(s);
                remote::load(s);
                find_host(s);
            })
        })
        .on_focus(focus_changed);
    // Greyed out until the first frame brings them in line with the state.
    menu::items(menu::Enabled::default())
        .into_iter()
        .fold(app, rune::App::menu_item)
}
