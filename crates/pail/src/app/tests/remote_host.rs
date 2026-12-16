//! No real SSH accounts or sockets. Drive the same Rune events as the desktop.
use super::*;
use pail_core::cli::ssh::Error;

fn shared() -> Vec<Sandbox> {
    vec![Sandbox {
        id: "shared".into(),
        name: "build".into(),
        status: "running".into(),
        agent: "codex".into(),
        ..Default::default()
    }]
}

fn prefs() -> Prefs {
    let mut p = Prefs::memory();
    p.set(
        "remote_mac",
        &remote::Config {
            name: "Dev server".into(),
            alias: "dev-server".into(),
        },
    )
    .unwrap();
    p
}

fn three() -> Backend {
    Backend {
        prefs: || {
            let mut p = prefs();
            p.set("docker_cloud_inventory", &true).unwrap();
            p
        },
        list: |_| Ok(shared()),
        list_cloud: |_| Ok(shared()),
        list_remote: |alias| {
            assert_eq!(alias, "dev-server");
            Ok(shared())
        },
        ..offline()
    }
}

fn ready(s: &State) -> bool {
    loaded(s) && s.remote.snapshot.last_success.is_some() && s.cloud.snapshot.last_success.is_some()
}

#[test]
fn ssh_selection_is_read_only_even_with_identical_names_and_ids() {
    let mut rt = launch_with((900., 664.), three());
    wait_until(&mut rt, ready);
    assert_eq!(rt.state.local_name(), Some("build"));
    click(&mut rt, "ssh:shared");
    assert_eq!(rt.state.selected_remote().unwrap().name, "build");
    assert!(rt.find("remote-details").is_some());
    assert!(selected(&rt.state).is_none());
    let enabled = menu::enabled(&rt.state);
    assert!(!enabled.stop && !enabled.open && !enabled.shell && !enabled.remove);
    rt.update(stop_sandbox);
    rt.update(|s, _| refresh(s));
    wait_until(&mut rt, |s| {
        !s.listing && !s.cloud.loading && !s.remote.loading
    });
    assert!(rt.state.selected_remote().is_some());
    click(&mut rt, "sandbox-search");
    rt.paste("dev-server");
    settle(&mut rt);
    assert_eq!(visible(&rt.state).count(), 1);
    assert!(rt.state.selected_remote().is_some());
    click(&mut rt, "settings-button");
    click(&mut rt, "settings-nav-cloud");
    click(&mut rt, "cloud-toggle");
    click(&mut rt, "settings-done");
    assert!(rt.state.selected_remote().is_some());
    assert_eq!(rt.state.sources().count(), 2);
}

#[test]
fn stale_inventory_drops_out_of_counts_and_recovers_independently() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let mut rt = launch_with(
        (900., 664.),
        Backend {
            list_remote: |_| match CALLS.fetch_add(1, Ordering::SeqCst) {
                1 => Err(Error::Offline),
                3 => Err(Error::HostKey),
                _ => Ok(shared()),
            },
            ..three()
        },
    );
    wait_until(&mut rt, ready);
    click(&mut rt, "ssh:shared");
    click(&mut rt, "refresh-remote");
    wait_until(&mut rt, |s| s.remote.error.is_some());
    assert_eq!(rt.state.live_count(Source::Remote), None);
    assert_eq!(
        text_of(&rt, "live-count").as_deref(),
        Some("2 running · 2 total")
    );
    assert!(rt.state.selected_remote().is_some());
    click(&mut rt, "remote-recovery");
    wait_until(&mut rt, |s| !s.remote.loading);
    assert_eq!(
        text_of(&rt, "live-count").as_deref(),
        Some("3 running · 3 total")
    );
    assert!(rt.state.selected_remote().is_some());
    click(&mut rt, "refresh-remote");
    wait_until(&mut rt, |s| !s.remote.loading);
    assert!(rt.state.remote.snapshot.sandboxes.is_empty());
    assert!(rt.state.selected.is_none());
    assert_eq!(rows(&rt.state), shared());
    assert_eq!(rt.state.cloud.snapshot.sandboxes, shared());
    refresh_and_wait(&mut rt, |s| {
        !s.listing && !s.cloud.loading && !s.remote.loading
    });
    assert_eq!(rt.state.remote.snapshot.sandboxes, shared());
    assert!(
        rt.state.selected.is_none(),
        "refresh cannot select a different source or a returning row"
    );
    click(&mut rt, "build");
    assert_eq!(rt.state.local_name(), Some("build"));
}

#[test]
fn setup_requires_a_successful_test_of_the_current_alias_and_accepts_empty_inventory() {
    let mut rt = launch_with(
        (900., 664.),
        Backend {
            list_remote: |alias| match alias {
                "mini" => Ok(vec![]),
                _ => Err(Error::Helper),
            },
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    click(&mut rt, "settings-button");
    click(&mut rt, "settings-nav-remote");
    assert_eq!(
        text_of(&rt, "settings-crumb").as_deref(),
        Some("Remote Host")
    );
    click(&mut rt, "remote-alias");
    rt.paste("mini");
    settle(&mut rt);
    click(&mut rt, "remote-save");
    assert!(rt.state.remote.config.is_none());
    click(&mut rt, "remote-test");
    settle(&mut rt);
    assert_eq!(text_of(&rt, "remote-check-2").as_deref(), Some("0 found"));
    click(&mut rt, "remote-alias");
    rt.paste("2");
    settle(&mut rt);
    click(&mut rt, "remote-save");
    assert!(rt.state.remote.config.is_none());
    click(&mut rt, "remote-test");
    assert_eq!(
        text_of(&rt, "remote-check-1").as_deref(),
        Some("Helper missing")
    );
    click(&mut rt, "remote-save");
    assert!(rt.state.remote.config.is_none());
    click(&mut rt, "settings-done");
    click(&mut rt, "settings-button");
    click(&mut rt, "remote-alias");
    rt.paste("mini");
    settle(&mut rt);
    click(&mut rt, "remote-test");
    click(&mut rt, "remote-save");
    assert_eq!(
        remote::Remote::saved(&rt.state.prefs).config.unwrap().alias,
        "mini"
    );
    assert!(rt.find("remote-empty").is_some());
    assert!(!rt.state.cloud.enabled);
}

#[test]
fn forgetting_cancels_an_outstanding_request_and_restores_local_only() {
    static HOLD: Mutex<()> = Mutex::new(());
    let hold = HOLD.lock().unwrap();
    let mut rt = launch_with(
        (900., 664.),
        Backend {
            prefs,
            list_remote: |_| {
                drop(HOLD.lock().unwrap());
                Ok(shared())
            },
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    assert!(rt.state.remote.loading);
    click(&mut rt, "settings-button");
    click(&mut rt, "settings-nav-remote");
    click(&mut rt, "remote-forget");
    assert!(rt.state.remote.config.is_some());
    click(&mut rt, "remote-confirm");
    drop(hold);
    settle(&mut rt);
    assert!(remote::Remote::saved(&rt.state.prefs).config.is_none());
    assert!(!rt.state.combined());
    assert!(rt.state.remote.snapshot.sandboxes.is_empty());
    assert!(rt.find("source-filter-trigger").is_none());
}

#[test]
fn ssh_does_not_depend_on_local_sbx() {
    let mut rt = launch_with(
        (900., 664.),
        Backend {
            check: || Cli::Missing,
            prefs,
            list_remote: |_| Ok(shared()),
            ..offline()
        },
    );
    wait_until(&mut rt, |s| s.cli == Cli::Missing && !s.remote.loading);
    assert!(rt.find("remote-details").is_some());
    assert!(rt.find("new-sandbox-button").is_none());
}

#[test]
fn remote_destination_cannot_create_a_sandbox_locally() {
    let mut rt = launch_with((900., 664.), three());
    wait_until(&mut rt, ready);
    click(&mut rt, "source-filter-trigger");
    click(&mut rt, "source-remote");
    open_new_sandbox(&mut rt);
    assert_eq!(rt.state.draft().unwrap().destination, Some(Source::Remote));
    assert!(rt.find("new-create").is_none());
    click(&mut rt, "new-use-local");
    choose_in(&mut rt, Some("/Users/dev/site"));
    click(&mut rt, "new-destination/segment1");
    rt.update(create_from_menu_or_return);
    settle(&mut rt);
    assert!(rt.find("new-read-only").is_some());
    click(&mut rt, "new-destination/segment0");
    assert_eq!(rt.state.draft().unwrap().name.text, "codex-site");
}

fn replace_field(rt: &mut Runtime<State>, key: &str, value: &str) {
    click(rt, key);
    rt.key(KeyEvent {
        key: Key::Command('a'),
        mods: Mods {
            cmd: true,
            ..Default::default()
        },
    });
    rt.paste(value);
    settle(rt);
}

#[test]
fn changing_the_alias_discards_a_late_answer_and_preserves_the_test_time() {
    static HOLD: Mutex<()> = Mutex::new(());
    static OLD_DONE: AtomicUsize = AtomicUsize::new(0);
    let hold = HOLD.lock().unwrap();
    let mut rt = launch_with(
        (900., 664.),
        Backend {
            prefs,
            list_remote: |alias| {
                let mut rows = shared();
                rows[0].name = alias.to_owned();
                if alias == "dev-server" {
                    drop(HOLD.lock().unwrap());
                    OLD_DONE.store(1, Ordering::SeqCst);
                }
                Ok(rows)
            },
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    assert!(rt.state.remote.loading);
    click(&mut rt, "settings-button");
    click(&mut rt, "settings-nav-remote");
    replace_field(&mut rt, "remote-alias", "new-host");
    click(&mut rt, "remote-test");
    assert_eq!(text_of(&rt, "remote-check-2").as_deref(), Some("1 found"));
    let before_save = std::time::SystemTime::now();
    click(&mut rt, "remote-save");
    assert_eq!(rt.state.remote.config.as_ref().unwrap().alias, "new-host");
    assert!(!rt.state.remote.loading);
    drop(hold);
    wait_until(&mut rt, |_| OLD_DONE.load(Ordering::SeqCst) == 1);
    assert_eq!(rt.state.remote.snapshot.sandboxes[0].name, "new-host");
    assert!(
        rt.state.remote.snapshot.last_success.unwrap() <= before_save,
        "Connect must preserve the time the test finished"
    );
}

#[test]
fn renaming_the_host_keeps_the_snapshot_and_needs_no_second_connection() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let mut rt = launch_with(
        (900., 664.),
        Backend {
            list_remote: |_| {
                CALLS.fetch_add(1, Ordering::SeqCst);
                Ok(shared())
            },
            ..three()
        },
    );
    wait_until(&mut rt, ready);
    let last = rt.state.remote.snapshot.last_success;
    click(&mut rt, "ssh:shared");
    click(&mut rt, "remote-manage");
    replace_field(&mut rt, "remote-name", "Lab");
    click(&mut rt, "remote-save");
    let saved = remote::Remote::saved(&rt.state.prefs).config.unwrap();
    assert_eq!(saved.name, "Lab");
    assert_eq!(saved.alias, "dev-server");
    assert_eq!(rt.state.remote.snapshot.last_success, last);
    assert!(rt.state.selected_remote().is_some());
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
}

#[test]
fn local_poll_never_starts_an_ssh_connection() {
    static LOCAL: AtomicUsize = AtomicUsize::new(0);
    static SSH: AtomicUsize = AtomicUsize::new(0);
    let mut rt = launch_with(
        (900., 664.),
        Backend {
            list: |_| {
                LOCAL.fetch_add(1, Ordering::SeqCst);
                Ok(shared())
            },
            list_remote: |_| {
                SSH.fetch_add(1, Ordering::SeqCst);
                Ok(shared())
            },
            ..three()
        },
    );
    wait_until(&mut rt, ready);
    let before = LOCAL.load(Ordering::SeqCst);
    let due = rt.state.next_poll;
    step_to(&mut rt, due + 0.1);
    wait_until(&mut rt, |s| !s.listing && !s.remote.loading);
    assert!(LOCAL.load(Ordering::SeqCst) > before);
    assert_eq!(SSH.load(Ordering::SeqCst), 1);
    refresh_and_wait(&mut rt, |s| !s.remote.loading);
    assert_eq!(SSH.load(Ordering::SeqCst), 2);
}

#[test]
fn losing_a_cloud_row_leaves_selection_empty_even_if_ssh_answers_next() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    let mut rt = launch_with(
        (900., 664.),
        Backend {
            list_cloud: |_| {
                if CALLS.fetch_add(1, Ordering::SeqCst) == 0 {
                    Ok(shared())
                } else {
                    Ok(Vec::new())
                }
            },
            ..three()
        },
    );
    wait_until(&mut rt, ready);
    click(&mut rt, "cloud:shared");
    click(&mut rt, "refresh-cloud");
    wait_until(&mut rt, |s| !s.cloud.loading);
    assert!(rt.state.selected.is_none());
    click(&mut rt, "refresh-remote");
    wait_until(&mut rt, |s| !s.remote.loading);
    assert!(rt.state.selected.is_none());
    click(&mut rt, "ssh:shared");
    assert!(rt.state.selected_remote().is_some());
}

#[test]
fn unexpected_remote_exit_shows_helper_details_instead_of_offline() {
    let mut rt = launch_with(
        (900., 664.),
        Backend {
            prefs,
            list_remote: |_| Err(Error::Command),
            ..offline()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && s.remote.error.is_some());
    click(&mut rt, "remote-recovery");
    assert_eq!(text_of(&rt, "remote-check-0").as_deref(), Some("Connected"));
    assert_eq!(
        text_of(&rt, "remote-check-1").as_deref(),
        Some("Command failed")
    );
    assert_eq!(
        text_of(&rt, "remote-hint").as_deref(),
        Some(Error::Command.message())
    );
}
