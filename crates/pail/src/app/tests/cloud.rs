//! The read-only cloud preview and local inventory have independent lifetimes.

use super::*;
use crate::app::cloud::Cloud;

fn enabled_prefs() -> Prefs {
    let mut prefs = Prefs::memory();
    prefs.set("docker_cloud_inventory", &true).unwrap();
    prefs
}

fn open_cloud(rt: &mut Runtime<State>) {
    click(rt, "settings-button");
    click(rt, "settings-nav-cloud");
}

fn finished(s: &State) -> bool {
    !s.cloud.loading
        && (s.cloud.snapshot.last_success.is_some() || s.cloud.snapshot.error.is_some())
}

#[test]
fn cloud_is_opt_in_and_never_replaces_a_local_row_with_the_same_name() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn list(path: &Path) -> Result<Vec<Sandbox>, String> {
        assert!(matches!(sample_ready(), Cli::Ready { path: p, .. } if p == path));
        CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(vec![Sandbox {
            id: "sbx_remote".into(),
            name: LONG_NAME.into(),
            status: "stopped".into(),
            ..Sandbox::default()
        }])
    }
    let mut rt = launch_with(
        (900.0, 664.0),
        Backend {
            list_cloud: list,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_cloud(&mut rt);
    assert_eq!(CALLS.load(Ordering::SeqCst), 0);
    assert!(rt.find("cloud-refresh").is_none());
    click(&mut rt, "cloud-toggle");
    wait_until(&mut rt, finished);
    assert_eq!(text_of(&rt, "cloud-name-0").as_deref(), Some(LONG_NAME));
    assert!(Cloud::saved(&rt.state.prefs).enabled);
    assert_eq!(selected(&rt.state).unwrap(), &samples()[0]);
    assert!(!menu::enabled(&rt.state).stop && !menu::enabled(&rt.state).remove);
    click(&mut rt, "cloud-toggle");
    assert!(!Cloud::saved(&rt.state.prefs).enabled);
    assert!(rt.state.cloud.snapshot.sandboxes.is_empty());
    assert!(rt.find("cloud-name-0").is_none());
    click(&mut rt, "settings-done");
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(rt.state.inventory.sandboxes(), samples());
}

#[test]
fn cloud_retries_keep_stale_rows_until_a_successful_empty_read() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        match CALLS.fetch_add(1, Ordering::SeqCst) {
            0 => Err("Sign in to Docker".into()),
            1 => Ok(vec![Sandbox {
                name: "build".into(),
                status: "running".into(),
                ..Sandbox::default()
            }]),
            2 => Err("Unavailable".into()),
            _ => Ok(vec![]),
        }
    }
    let mut rt = launch_with(
        (900.0, 664.0),
        Backend {
            prefs: enabled_prefs,
            list_cloud: list,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    assert_eq!(CALLS.load(Ordering::SeqCst), 0);
    open_cloud(&mut rt);
    wait_until(&mut rt, finished);
    assert_eq!(
        text_of(&rt, "cloud-error").as_deref(),
        Some("Sign in to Docker")
    );
    assert!(rt.state.refresh_failed.is_none());
    assert!(loaded(&rt.state));
    click(&mut rt, "cloud-refresh");
    wait_until(&mut rt, finished);
    let when = rt.state.cloud.snapshot.last_success.unwrap();
    // Require detection even on a CI runner set to UTC, where a silent fallback looks correct.
    let zone = jiff::tz::TimeZone::try_system().expect("Pail must detect the Mac's time zone");
    let local = jiff::Timestamp::try_from(when)
        .unwrap()
        .to_zoned_datetime(zone);
    let stamp = local.strftime("%b %-d, %H:%M:%S");
    assert_eq!(
        text_of(&rt, "cloud-updated"),
        Some(format!("Updated · {stamp}"))
    );
    assert!(rt.find("cloud-error").is_none());
    click(&mut rt, "cloud-refresh");
    wait_until(&mut rt, finished);
    assert_eq!(rt.state.cloud.snapshot.last_success, Some(when));
    assert_eq!(
        text_of(&rt, "cloud-updated"),
        Some(format!("Last known results · {stamp}"))
    );
    assert_eq!(text_of(&rt, "cloud-name-0").as_deref(), Some("build"));
    assert_eq!(text_of(&rt, "cloud-error").as_deref(), Some("Unavailable"));
    click(&mut rt, "cloud-refresh");
    wait_until(&mut rt, finished);
    assert_eq!(
        text_of(&rt, "cloud-status").as_deref(),
        Some("No cloud sandboxes")
    );
    assert!(rt.find("cloud-name-0").is_none());
    assert!(rt.find("cloud-error").is_none());
}

#[test]
fn local_failure_does_not_block_cloud_and_disabling_discards_a_late_answer() {
    static HOLD: Mutex<()> = Mutex::new(());
    static STARTED: AtomicUsize = AtomicUsize::new(0);
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        if STARTED.fetch_add(1, Ordering::SeqCst) == 0 {
            drop(HOLD.lock().unwrap());
            return Err("old error".into());
        }
        Ok(vec![])
    }
    let hold = HOLD.lock().unwrap();
    let mut rt = launch_with(
        (900.0, 664.0),
        Backend {
            prefs: enabled_prefs,
            list_cloud: list,
            list: |_| Err("daemon unavailable".into()),
            ..offline()
        },
    );
    wait_until(&mut rt, |s| matches!(s.inventory, Inventory::Failed(_)));
    open_cloud(&mut rt);
    wait_until(&mut rt, |_| STARTED.load(Ordering::SeqCst) == 1);
    assert!(rt.state.cloud.loading);
    click(&mut rt, "cloud-toggle");
    click(&mut rt, "cloud-toggle");
    wait_until(&mut rt, finished);
    drop(hold);
    settle(&mut rt);
    assert!(rt.state.cloud.snapshot.error.is_none());
    assert!(rt.state.cloud.snapshot.last_success.is_some());
    assert!(matches!(rt.state.inventory, Inventory::Failed(_)));
    click(&mut rt, "settings-done");
    assert!(rt.state.cloud.snapshot.last_success.is_none());
}
