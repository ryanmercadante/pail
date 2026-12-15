//! Docker Cloud is an opt-in preview in Settings. Its rows never enter the local
//! selection, terminal, policy or sandbox action paths.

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

    /// Forget account data on exit and invalidate any outstanding answer.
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
    if s.cloud.enabled {
        load(s);
    } else {
        s.cloud.clear();
    }
}

pub(super) fn retry(s: &mut State) {
    match s.cli {
        Cli::Missing | Cli::Failed { .. } => start_check(s),
        _ => load(s),
    }
}

/// Only query while the page is open. The local polling timer never calls this.
pub(super) fn load(s: &mut State) {
    if !s.cloud.enabled || !s.settings_open() || s.settings_page != Page::Cloud {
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
                s.cloud.loading = false;
                s.cloud.snapshot.record(result, SystemTime::now());
            }
        },
    ) {
        s.cloud.loading = false;
        s.cloud.snapshot.record(Err(message), SystemTime::now());
    }
}
