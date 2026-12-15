//! Opt-in, read-only Docker Cloud inventory. Refresh independently of local polling.

use super::*;
use pail_core::source::Snapshot;
use std::time::SystemTime;

const ENABLED: &str = "docker_cloud_inventory";

#[derive(Default)]
pub(super) struct Cloud {
    pub enabled: bool,
    pub loading: bool,
    pub snapshot: Snapshot,
    requests: Seq,
}

impl Cloud {
    pub(super) fn saved(prefs: &Prefs) -> Self {
        Self {
            enabled: prefs.get(ENABLED).unwrap_or(false),
            ..Self::default()
        }
    }

    /// Forget account data when disabled and invalidate any outstanding answer.
    pub(super) fn clear(&mut self) {
        self.requests.next();
        self.loading = false;
        self.snapshot = Snapshot::default();
    }
}

pub(super) fn toggle(s: &mut State) {
    s.cloud.enabled = !s.cloud.enabled;
    if let Err(e) = s.prefs.set(ENABLED, &s.cloud.enabled) {
        eprintln!("pail: couldn't save settings: {e}");
    }
    let destination = s.cloud.enabled.then_some(Source::Mac);
    if let Some(draft) = s.draft_mut() {
        draft.destination = destination;
    }
    if s.cloud.enabled {
        load(s);
    } else {
        s.cloud.clear();
        s.filters = Filters::default();
        if s.local_name().is_none() {
            let next = visible(s).next().map(Entry::selection);
            s.selected = next;
            s.hosts_collapsed = false;
            start_card(s);
        }
    }
}

pub(super) fn retry(s: &mut State) {
    match s.cli {
        Cli::Missing | Cli::Failed { .. } => start_check(s),
        _ => load(s),
    }
}

/// Query on launch, opt-in, manual refresh and return to the window.
pub(super) fn load(s: &mut State) {
    if !s.cloud.enabled {
        return;
    }
    let path = match &s.cli {
        Cli::Checking => return,
        Cli::Missing | Cli::Failed { .. } => {
            s.cloud.clear();
            s.cloud.snapshot.error =
                Some("Docker Sandboxes is unavailable. Check your sbx installation.".into());
            return;
        }
        Cli::Ready { path, .. } => path.clone(),
    };
    if s.cloud.loading {
        return;
    }
    let attempt = s.cloud.requests.next();
    s.cloud.loading = true;
    let list = s.backend.list_cloud;
    if let Err(message) = in_background(
        s,
        "sbx --cloud ls",
        move || (attempt, list(&path)),
        |s, (attempt, result), _| {
            if attempt == s.cloud.requests.current() {
                record(s, result);
            }
        },
    ) {
        record(s, Err(message));
    }
}

fn record(s: &mut State, result: Result<Vec<Sandbox>, String>) {
    s.cloud.loading = false;
    // Never keep another account's inventory visible after losing access.
    if let Err(message) = &result
        && access_error(message)
    {
        s.cloud.snapshot = Snapshot::default();
    }
    s.cloud.snapshot.record(result, SystemTime::now());
    // Don't steal the selection on a slow answer or travel from cloud
    // to local on a failed refresh. The local list wins on startup.
    if s.local_name().is_none()
        && (!matches!(s.inventory, Inventory::Loading) || s.filters.source == Some(Source::Cloud))
    {
        let next = visible(s)
            .filter(|e| e.source == Source::Cloud)
            .find(|e| s.selected.as_ref().is_none_or(|key| e.matches(key)))
            .map(Entry::selection);
        s.selected = next;
    }
}

pub(super) fn access_error(message: &str) -> bool {
    message.contains("sbx login") || message.contains("Sign in to Docker")
}
