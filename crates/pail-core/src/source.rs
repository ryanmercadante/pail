//! Read-only sandbox inventory. Clients can list sources on separate background tasks
//! and apply each answer as it arrives.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::SystemTime;

use crate::cli::sbx;
use crate::sandbox::Sandbox;

pub trait SandboxSource {
    /// Stable within the client's configuration, independent of the display name.
    fn id(&self) -> &str;

    /// A complete snapshot of this source. Blocks until it answers.
    fn list(&self) -> Result<Vec<Sandbox>, String>;
}

/// This Mac, using the CLI found by the desktop app's existing version check.
pub struct Local<'a> {
    pub sbx: &'a Path,
}

impl SandboxSource for Local<'_> {
    fn id(&self) -> &str {
        "local"
    }

    fn list(&self) -> Result<Vec<Sandbox>, String> {
        sbx::list(self.sbx)
    }
}

/// The account currently signed in through sbx. Listing is the only cloud operation.
pub struct DockerCloud<'a> {
    pub sbx: &'a Path,
}

impl SandboxSource for DockerCloud<'_> {
    fn id(&self) -> &str {
        "docker-cloud"
    }

    fn list(&self) -> Result<Vec<Sandbox>, String> {
        sbx::list_cloud(self.sbx)
    }
}

/// An owned answer so the source can go out of scope before the client receives it.
pub struct Listing {
    source: String,
    result: Result<Vec<Sandbox>, String>,
    finished: SystemTime,
}

impl Listing {
    pub fn read(source: &dyn SandboxSource) -> Self {
        Self {
            source: source.id().to_owned(),
            result: source.list(),
            finished: SystemTime::now(),
        }
    }
}

/// A failed refresh leaves the last good snapshot available for display.
#[derive(Default)]
pub struct Snapshot {
    pub sandboxes: Vec<Sandbox>,
    pub last_success: Option<SystemTime>,
    pub error: Option<String>,
}

impl Snapshot {
    /// Record a complete read. A successful empty list clears any previous rows.
    pub fn record(&mut self, result: Result<Vec<Sandbox>, String>, finished: SystemTime) {
        match result {
            Ok(sandboxes) => {
                self.sandboxes = sandboxes;
                self.last_success = Some(finished);
                self.error = None;
            }
            Err(message) => self.error = Some(message),
        }
    }
}

#[derive(Default)]
pub struct Inventory {
    sources: BTreeMap<String, Snapshot>,
}

impl Inventory {
    /// Apply the latest answer for one source. Clients discard superseded requests
    /// before calling this, just as they do for a local refresh.
    pub fn apply(&mut self, listing: Listing) {
        self.sources
            .entry(listing.source)
            .or_default()
            .record(listing.result, listing.finished);
    }

    pub fn snapshot(&self, source: &str) -> Option<&Snapshot> {
        self.sources.get(source)
    }

    /// Keep the source with each row, even when two providers return identical IDs.
    /// Stale results remain accessible through [Self::snapshot] only.
    pub fn live(&self) -> impl Iterator<Item = (&str, &Sandbox)> {
        self.sources
            .iter()
            .filter(|(_, snapshot)| snapshot.error.is_none())
            .flat_map(|(source, snapshot)| {
                snapshot.sandboxes.iter().map(|sb| (source.as_str(), sb))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(&'static str, Result<Vec<Sandbox>, String>);

    impl SandboxSource for Fake {
        fn id(&self) -> &str {
            self.0
        }

        fn list(&self) -> Result<Vec<Sandbox>, String> {
            self.1.clone()
        }
    }

    #[test]
    fn identical_names_and_ids_on_different_sources_stay_distinct() {
        let mut inventory = Inventory::default();
        for (source, status) in [("mini", "stopped"), ("air", "running")] {
            let build = Sandbox {
                id: "123".into(),
                name: "build".into(),
                status: status.into(),
                ..Sandbox::default()
            };
            inventory.apply(Listing::read(&Fake(source, Ok(vec![build]))));
        }
        let rows: Vec<_> = inventory
            .live()
            .map(|(source, sb)| (source, sb.id.as_str(), sb.name.as_str(), sb.status.as_str()))
            .collect();
        assert_eq!(
            rows,
            [
                ("air", "123", "build", "running"),
                ("mini", "123", "build", "stopped"),
            ]
        );
    }

    #[test]
    fn a_failed_refresh_only_marks_that_source_stale_and_an_empty_success_clears_it() {
        let mut inventory = Inventory::default();
        let build = Sandbox {
            name: "build".into(),
            ..Sandbox::default()
        };
        let down = Fake("mini", Err("unreachable".into()));
        inventory.apply(Listing::read(&down));
        assert!(inventory.snapshot("mini").unwrap().last_success.is_none());

        inventory.apply(Listing::read(&Fake("air", Ok(vec![build.clone()]))));
        inventory.apply(Listing::read(&Fake("mini", Ok(vec![build.clone()]))));
        let last = inventory.snapshot("mini").unwrap().last_success.unwrap();
        inventory.apply(Listing::read(&down));

        let stale = inventory.snapshot("mini").unwrap();
        assert_eq!(stale.error.as_deref(), Some("unreachable"));
        assert_eq!(stale.last_success, Some(last));
        assert_eq!(stale.sandboxes, std::slice::from_ref(&build));
        assert_eq!(inventory.live().collect::<Vec<_>>(), [("air", &build)]);

        inventory.apply(Listing::read(&Fake("mini", Ok(vec![]))));
        let recovered = inventory.snapshot("mini").unwrap();
        assert!(recovered.sandboxes.is_empty());
        assert!(recovered.error.is_none());
        assert!(recovered.last_success.is_some());
        assert_eq!(inventory.live().collect::<Vec<_>>(), [("air", &build)]);
    }
}
