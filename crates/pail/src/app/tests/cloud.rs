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
    wait_until(&mut rt, finished);
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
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
    assert!(rt.state.cloud.snapshot.last_success.is_some());
}

fn same_name(_: &Path) -> Result<Vec<Sandbox>, String> {
    Ok(vec![Sandbox {
        id: "shared".into(),
        name: "build".into(),
        agent: "codex".into(),
        status: "running".into(),
        ..Sandbox::default()
    }])
}

fn both() -> Backend {
    Backend {
        prefs: enabled_prefs,
        list: same_name,
        list_cloud: same_name,
        ..offline()
    }
}

#[test]
fn identical_names_and_ids_never_route_a_cloud_action_to_this_mac() {
    static STOPS: AtomicUsize = AtomicUsize::new(0);
    let mut rt = launch_with(
        (900., 664.),
        Backend {
            stop: |_, name| {
                assert_eq!(name, "build");
                STOPS.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
            ..both()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && finished(s));
    assert_eq!(rt.state.local_name(), Some("build"));
    click(&mut rt, "sandbox-search");
    rt.paste("BUILD");
    settle(&mut rt);
    assert_eq!(visible(&rt.state).count(), 2);
    press(&mut rt, Key::Down);
    assert!(rt.state.selected_cloud().is_some());
    assert!(selected(&rt.state).is_none());
    assert!(rt.find("cloud-details").is_some());
    for key in [
        "detail-stop",
        "detail-open",
        "detail-shell",
        "add-port",
        "detail-actions",
    ] {
        assert!(rt.find(key).is_none(), "{key}");
    }
    let enabled = menu::enabled(&rt.state);
    assert!(!enabled.stop && !enabled.remove && !enabled.open && !enabled.shell);
    rt.update(stop_sandbox);
    rt.update(|s, _| refresh(s));
    wait_until(&mut rt, |s| !s.listing && finished(s));
    assert!(rt.state.selected_cloud().is_some());
    assert!(rt.state.ports.get("build").is_none());
    assert!(rt.state.blocked.get("build").is_none());
    assert_eq!(STOPS.load(Ordering::SeqCst), 0);
    click(&mut rt, "build");
    click(&mut rt, "detail-stop");
    wait_until(&mut rt, |s| s.stopping.is_empty());
    assert_eq!(STOPS.load(Ordering::SeqCst), 1);
    assert_eq!(rt.state.cloud.snapshot.sandboxes[0].status, "running");
}

#[test]
fn filters_and_cloud_opt_out_keep_actions_on_visible_rows() {
    let mut rt = launch_with((900., 664.), both());
    wait_until(&mut rt, |s| loaded(s) && finished(s));
    click(&mut rt, "source-filter-trigger");
    click(&mut rt, "source-cloud");
    assert!(rt.state.selected_cloud().is_some());
    assert!(rt.find("build").is_none());
    click(&mut rt, "status-filter-trigger");
    click(&mut rt, "status-stopped");
    assert!(rt.state.selected.is_none());
    assert!(rt.find("search-empty").is_some());
    click(&mut rt, "clear-search");
    assert!(rt.state.selected_cloud().is_some());
    open_cloud(&mut rt);
    click(&mut rt, "cloud-toggle");
    click(&mut rt, "settings-done");
    assert!(rt.find("source-filter-trigger").is_none());
    assert!(rt.find("cloud:shared").is_none());
    assert_eq!(rt.state.local_name(), Some("build"));
    assert!(menu::enabled(&rt.state).stop);
    open_new_sandbox(&mut rt);
    assert!(rt.find("new-destination").is_none());
}

#[test]
fn cloud_destination_cannot_create_and_switching_back_preserves_the_form() {
    static CREATES: AtomicUsize = AtomicUsize::new(0);
    let mut rt = launch_with(
        (900., 664.),
        Backend {
            create: |_, r| {
                assert_eq!(r.name, "codex-site");
                CREATES.fetch_add(1, Ordering::SeqCst);
                Ok(())
            },
            list: |path| {
                let mut local = same_name(path)?;
                if CREATES.load(Ordering::SeqCst) > 0 {
                    local.push(made("codex-site", Path::new("/Users/dev/site")));
                }
                Ok(local)
            },
            ..both()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && finished(s));
    click(&mut rt, "source-filter-trigger");
    click(&mut rt, "source-cloud");
    open_new_sandbox(&mut rt);
    assert!(rt.find("new-create").is_none());
    click(&mut rt, "new-use-local");
    choose_in(&mut rt, Some("/Users/dev/site"));
    click(&mut rt, "new-destination/segment1");
    assert!(rt.find("new-read-only").is_some());
    rt.update(create_from_menu_or_return);
    settle(&mut rt);
    assert_eq!(CREATES.load(Ordering::SeqCst), 0);
    click(&mut rt, "new-destination/segment0");
    assert_eq!(rt.state.draft().unwrap().name.text, "codex-site");
    click(&mut rt, "new-create");
    wait_until(&mut rt, |s| s.draft().is_none());
    assert_eq!(rt.state.local_name(), Some("codex-site"));
    assert!(rt.find("codex-site").is_some());
    assert_eq!(CREATES.load(Ordering::SeqCst), 1);
}

#[test]
fn cloud_outage_keeps_last_known_rows_until_access_is_revoked() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let mut rt = launch_with(
        (900., 664.),
        Backend {
            list_cloud: |path| match CALLS.fetch_add(1, Ordering::SeqCst) {
                0 => same_name(path),
                1 => Err("Unavailable".into()),
                _ => Err("Sign in to Docker with sbx login in Terminal, then retry.".into()),
            },
            ..both()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && finished(s));
    click(&mut rt, "cloud:shared");
    click(&mut rt, "refresh-cloud");
    wait_until(&mut rt, finished);
    assert!(rt.state.selected_cloud().is_some());
    assert_eq!(
        text_of(&rt, "live-count").as_deref(),
        Some("1 running · 1 total")
    );
    click(&mut rt, "cloud-reload");
    wait_until(&mut rt, finished);
    assert!(rt.state.cloud.snapshot.sandboxes.is_empty());
    assert!(rt.state.cloud.snapshot.last_success.is_none());
    assert!(rt.find("cloud:shared").is_none());
    click(&mut rt, "cloud-recovery");
    assert!(rt.find("cloud-error").is_some());
}

#[test]
fn a_failed_mac_keeps_cloud_visible_and_the_smallest_window_usable() {
    let mut rt = launch_with(
        MIN_WINDOW,
        Backend {
            list: |_| Err("daemon unavailable".into()),
            ..both()
        },
    );
    wait_until(&mut rt, |s| {
        matches!(s.inventory, Inventory::Failed(_)) && finished(s)
    });
    assert!(rt.state.selected_cloud().is_some());
    assert!(rt.find("local-recovery").is_some());
    assert!(rt.find("cloud-details").is_some());
    drag_divider(&mut rt, SIDEBAR_MIN - SIDEBAR_DEFAULT);
    assert_layout(&rt, MIN_WINDOW);
    let [x, _, width, _] = rect(&rt, "status-filter-trigger");
    assert!(x + width <= SIDEBAR_MIN);
    drag_divider(&mut rt, 1000.);
    assert_layout(&rt, MIN_WINDOW);
    let [x, _, width, _] = rect(&rt, "cloud-reload");
    assert!(x + width <= MIN_WINDOW.0);
}

#[test]
fn cloud_refresh_is_independent_of_the_local_poll_and_finishes_after_settings_closes() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static HOLD: Mutex<()> = Mutex::new(());
    let hold = HOLD.lock().unwrap();
    let mut rt = launch_with(
        (900., 664.),
        Backend {
            list_cloud: |path| {
                CALLS.fetch_add(1, Ordering::SeqCst);
                drop(HOLD.lock().unwrap());
                same_name(path)
            },
            ..both()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && CALLS.load(Ordering::SeqCst) == 1);
    open_cloud(&mut rt);
    click(&mut rt, "settings-done");
    assert!(rt.state.cloud.loading);
    drop(hold);
    wait_until(&mut rt, finished);
    assert!(rt.find("cloud:shared").is_some());
    let due = rt.state.next_poll;
    step_to(&mut rt, due + 0.1);
    wait_until(&mut rt, |s| !s.listing);
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    focus_window(&mut rt);
    wait_until(&mut rt, |s| {
        finished(s) && CALLS.load(Ordering::SeqCst) == 2
    });
    assert_eq!(rt.state.local_name(), Some("build"));
}

#[test]
fn failed_local_refresh_disables_local_actions_until_recovery() {
    let mut rt = launch_with((900., 664.), both());
    wait_until(&mut rt, |s| loaded(s) && finished(s));
    rt.update(|s, _| {
        let attempt = s.listings.next();
        listed(s, (attempt, Err("temporarily unavailable".into())));
        s.next_poll = 3600.0;
    });
    settle(&mut rt);
    assert!(rt.find("detail-stop").is_none());
    assert!(!menu::enabled(&rt.state).open);
    assert_eq!(
        text_of(&rt, "live-count").as_deref(),
        Some("1 running · 1 total")
    );
    click(&mut rt, "cloud:shared");
    assert!(rt.state.selected_cloud().is_some());
    click(&mut rt, "local-recovery");
    wait_until(&mut rt, |s| !s.listing && s.refresh_failed.is_none());
    assert!(rt.state.selected_cloud().is_some());
    click(&mut rt, "build");
    assert!(menu::enabled(&rt.state).stop);
}
