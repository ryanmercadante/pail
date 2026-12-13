//! Finding sbx and listing the sandboxes, and keeping the list current.

use super::*;

#[test]
fn the_check_runs_off_the_ui_thread_and_the_rows_appear_when_the_cli_answers() {
    static CHECKED_ON: OnceLock<ThreadId> = OnceLock::new();
    static GO: Mutex<()> = Mutex::new(());
    fn held_check() -> Cli {
        CHECKED_ON.set(std::thread::current().id()).unwrap();
        let _go = GO.lock().unwrap();
        sample_ready()
    }

    // Hold the check until the UI has shown that it's waiting.
    let hold = GO.lock().unwrap();
    let mut rt = launch((900.0, 600.0), held_check);
    settle(&mut rt);
    assert_eq!(rt.state.cli, Cli::Checking);
    assert_eq!(
        text_of(&rt, "setup/title").as_deref(),
        Some("Looking for Docker Sandboxes…")
    );
    assert!(
        rt.find(LONG_NAME).is_none(),
        "no rows before the CLI answers"
    );
    press(&mut rt, Key::Down);
    assert_eq!(
        rt.state.selected, None,
        "arrows select nothing while there are no rows"
    );

    drop(hold);
    wait_until(&mut rt, loaded);
    assert_ne!(
        CHECKED_ON.get(),
        Some(&std::thread::current().id()),
        "the check ran on another thread"
    );
    assert_shows(&rt, &samples()[0]);
    assert_eq!(text_of(&rt, "cli-version").as_deref(), Some("sbx v0.55.0"));
}

#[test]
fn a_missing_cli_shows_how_to_install_it_and_retry_finds_it() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn installed_after_first_look() -> Cli {
        if CALLS.fetch_add(1, Ordering::SeqCst) == 0 {
            Cli::Missing
        } else {
            sample_ready()
        }
    }

    let mut rt = launch((900.0, 600.0), installed_after_first_look);
    wait_for(&mut rt, |cli| *cli == Cli::Missing);
    assert_eq!(
        text_of(&rt, "setup/title").as_deref(),
        Some("Docker Sandboxes isn't installed")
    );
    assert_eq!(
        text_of(&rt, "setup/code").as_deref(),
        Some(sbx::INSTALL_COMMANDS)
    );
    assert!(
        rt.find("setup-docs").is_some(),
        "links to the install guide"
    );
    assert!(rt.find(LONG_NAME).is_none(), "no rows without the CLI");

    click(&mut rt, "setup-retry");
    wait_until(&mut rt, loaded);
    assert_eq!(CALLS.load(Ordering::SeqCst), 2);
    assert_shows(&rt, &samples()[0]);
}

#[test]
fn a_failing_cli_shows_what_it_said_and_retry_asks_again() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn broken() -> Cli {
        CALLS.fetch_add(1, Ordering::SeqCst);
        Cli::Failed {
            message: "error: sandboxd is not running".into(),
        }
    }

    let mut rt = launch((900.0, 600.0), broken);
    wait_for(&mut rt, |cli| matches!(cli, Cli::Failed { .. }));
    assert_eq!(
        text_of(&rt, "setup/title").as_deref(),
        Some("Docker Sandboxes didn't respond")
    );
    assert_eq!(
        text_of(&rt, "setup/code").as_deref(),
        Some("error: sandboxd is not running")
    );

    click(&mut rt, "setup-retry");
    wait_for(&mut rt, |_| CALLS.load(Ordering::SeqCst) == 2);
    wait_for(&mut rt, |cli| matches!(cli, Cli::Failed { .. }));
    assert!(
        rt.find("setup-retry").is_some(),
        "Retry stays for another try"
    );
}

#[test]
fn a_long_error_scrolls_and_leaves_retry_in_the_card() {
    fn wordy() -> Cli {
        let line =
            "error: something went wrong in a way that takes a long sentence to explain properly";
        Cli::Failed {
            message: [line; 12].join("\n"),
        }
    }
    let mut rt = launch(MIN_WINDOW, wordy);
    wait_for(&mut rt, |cli| matches!(cli, Cli::Failed { .. }));
    drag_divider(&mut rt, 1000.0);
    let [_, card_y, _, card_h] = rect(&rt, "main-pane");
    let [_, y, _, h] = rect(&rt, "setup-retry");
    assert!(
        y + h <= card_y + card_h,
        "Retry ends at {} inside a card ending at {}",
        y + h,
        card_y + card_h
    );
}

#[test]
fn a_sandbox_created_with_the_cli_is_listed_with_its_details() {
    fn one(_: &Path) -> Result<Vec<Sandbox>, String> {
        Ok(vec![Sandbox {
            name: "opencode-learn".into(),
            status: "stopped".into(),
            agent: "opencode".into(),
            workspaces: vec!["/Users/dev/learn ai/starter".into()],
            ..Sandbox::default()
        }])
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: one,
            create: create_ok,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    assert!(rt.find("opencode-learn").is_some(), "its row is listed");
    assert_shows(&rt, &one(Path::new("/")).unwrap()[0]);
}

#[test]
fn the_list_comes_from_the_sbx_that_answered_and_shows_loading_until_then() {
    static ASKED: Mutex<Option<PathBuf>> = Mutex::new(None);
    static GO: Mutex<()> = Mutex::new(());
    fn held_list(sbx: &Path) -> Result<Vec<Sandbox>, String> {
        *ASKED.lock().unwrap() = Some(sbx.to_owned());
        let _go = GO.lock().unwrap();
        Ok(samples())
    }

    let hold = GO.lock().unwrap();
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: held_list,
            create: create_ok,
            ..offline()
        },
    );
    wait_for(&mut rt, |cli| matches!(cli, Cli::Ready { .. }));
    assert_eq!(rt.state.inventory, Inventory::Loading);
    assert_eq!(
        text_of(&rt, "inventory/title").as_deref(),
        Some("Loading sandboxes…")
    );
    assert!(rt.find(LONG_NAME).is_none(), "no rows until sbx ls answers");

    drop(hold);
    wait_until(&mut rt, loaded);
    assert_eq!(
        ASKED.lock().unwrap().as_deref(),
        Some(Path::new("/opt/homebrew/bin/sbx"))
    );
    assert_shows(&rt, &samples()[0]);
}

#[test]
fn no_sandboxes_says_so_and_can_check_again() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn none(_: &Path) -> Result<Vec<Sandbox>, String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    }

    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: none,
            create: create_ok,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    assert_eq!(
        text_of(&rt, "inventory/title").as_deref(),
        Some("No sandboxes yet")
    );
    assert_eq!(
        text_of(&rt, "detail-empty"),
        None,
        "not the nothing-selected card"
    );
    assert_eq!(rt.state.selected, None);

    click(&mut rt, "inventory-reload");
    wait_until(&mut rt, |s| loaded(s) && CALLS.load(Ordering::SeqCst) == 2);
    assert_eq!(
        text_of(&rt, "inventory/title").as_deref(),
        Some("No sandboxes yet")
    );
    click(&mut rt, "inventory-create");
    assert!(rt.state.draft().is_some());
}

#[test]
fn a_failed_list_shows_what_sbx_said_and_retry_lists_again() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn slow_then_fine(_: &Path) -> Result<Vec<Sandbox>, String> {
        match CALLS.fetch_add(1, Ordering::SeqCst) {
            0 => Err("sbx ls didn't finish within 15 seconds.".into()),
            _ => Ok(samples()),
        }
    }

    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: slow_then_fine,
            create: create_ok,
            ..offline()
        },
    );
    wait_until(&mut rt, |s| matches!(s.inventory, Inventory::Failed(_)));
    assert_eq!(
        text_of(&rt, "inventory/title").as_deref(),
        Some("Couldn't list sandboxes")
    );
    assert_eq!(
        text_of(&rt, "inventory/code").as_deref(),
        Some("sbx ls didn't finish within 15 seconds.")
    );
    assert_eq!(
        text_of(&rt, "cli-version").as_deref(),
        Some("sbx v0.55.0"),
        "the CLI itself is fine"
    );

    click(&mut rt, "inventory-reload");
    wait_until(&mut rt, loaded);
    assert_shows(&rt, &samples()[0]);
}

#[test]
fn a_sandbox_with_two_workspaces_lists_both_marking_the_read_only_one() {
    let mut rt = runtime((900.0, 600.0));
    click(&mut rt, "claude-api-server");
    assert_eq!(
        text_of(&rt, "detail-workspace/value").as_deref(),
        Some("/Users/dev/code/api-server")
    );
    assert_eq!(
        text_of(&rt, "detail-extra-0/value").as_deref(),
        Some("/Users/dev/code/shared-protos (read-only)")
    );
}

#[test]
fn the_list_refreshes_itself_every_few_seconds_in_front() {
    static LISTED: Mutex<Vec<Sandbox>> = Mutex::new(Vec::new());
    fn current(_: &Path) -> Result<Vec<Sandbox>, String> {
        Ok(LISTED.lock().unwrap().clone())
    }
    *LISTED.lock().unwrap() = samples();
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: current,
            create: create_ok,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);

    LISTED.lock().unwrap()[0].status = "stopped".into();
    let due = rt.state.next_poll;
    step_to(&mut rt, due - 0.1);
    assert_eq!(
        status_of(&rt.state, LONG_NAME).as_deref(),
        Some("running"),
        "not before it's due"
    );
    step_to(&mut rt, due + 0.1);
    wait_until(&mut rt, |s| {
        status_of(s, LONG_NAME).as_deref() == Some("stopped")
    });
    assert!(
        (rt.state.next_poll - due - POLL_FRONT).abs() < 0.2,
        "the next comes {POLL_FRONT} s later: {} after {due}",
        rt.state.next_poll
    );
    assert_shows(&rt, &LISTED.lock().unwrap()[0]);
}

#[test]
fn behind_other_windows_it_refreshes_every_thirty_seconds() {
    static LISTED: Mutex<Vec<Sandbox>> = Mutex::new(Vec::new());
    fn current(_: &Path) -> Result<Vec<Sandbox>, String> {
        Ok(LISTED.lock().unwrap().clone())
    }
    *LISTED.lock().unwrap() = samples();
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: current,
            create: create_ok,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);

    rt.window_focus(false);
    let due = rt.state.next_poll;
    step_to(&mut rt, due + 0.1);
    wait_until(&mut rt, |s| !s.listing);
    let due = rt.state.next_poll;
    assert!(
        due - clock(&mut rt) > POLL_BEHIND - 2.0,
        "the one already due runs, then they slow down"
    );

    LISTED.lock().unwrap()[1].status = "running".into();
    step_to(&mut rt, due - 0.5);
    assert_eq!(
        status_of(&rt.state, "codex-pail").as_deref(),
        Some("stopped"),
        "not before it's due"
    );
    step_to(&mut rt, due + 0.1);
    wait_until(&mut rt, |s| {
        status_of(s, "codex-pail").as_deref() == Some("running")
    });

    LISTED.lock().unwrap()[1].status = "stopped".into();
    rt.window_focus(true);
    wait_until(&mut rt, |s| {
        status_of(s, "codex-pail").as_deref() == Some("stopped")
    });
    assert!(
        rt.state.next_poll - clock(&mut rt) <= POLL_FRONT,
        "coming to the front refreshes at once, then often"
    );
}

#[test]
fn a_slow_listing_isnt_asked_for_again_until_it_answers() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static HOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static GO: Mutex<()> = Mutex::new(());
    fn slow(_: &Path) -> Result<Vec<Sandbox>, String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        if HOLD.load(Ordering::SeqCst) {
            drop(GO.lock())
        }
        Ok(samples())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: slow,
            create: create_ok,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);

    let go = GO.lock().unwrap();
    HOLD.store(true, Ordering::SeqCst);
    let (before, now) = (CALLS.load(Ordering::SeqCst), clock(&mut rt));
    step_to(&mut rt, now + 4.0 * POLL_FRONT);
    assert_eq!(
        CALLS.load(Ordering::SeqCst),
        before + 1,
        "one listing out at a time"
    );
    drop(go);
    wait_until(&mut rt, |s| !s.listing);
    assert!(loaded(&rt.state));
}

#[test]
fn a_failed_refresh_keeps_the_list_and_says_so() {
    static FAIL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    fn flaky(_: &Path) -> Result<Vec<Sandbox>, String> {
        if FAIL.load(Ordering::SeqCst) {
            Err("error: sandboxd is not running".into())
        } else {
            Ok(samples())
        }
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: flaky,
            create: create_ok,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    click(&mut rt, &samples()[2].name);

    FAIL.store(true, Ordering::SeqCst);
    refresh_and_wait(&mut rt, |s| s.refresh_failed.is_some());
    assert_eq!(
        rt.state.inventory.sandboxes().len(),
        samples().len(),
        "the list stays up"
    );
    assert_shows(&rt, &samples()[2]);
    assert_eq!(
        text_of(&rt, "refresh-failed").as_deref(),
        Some("Couldn't refresh")
    );

    FAIL.store(false, Ordering::SeqCst);
    refresh_and_wait(&mut rt, |s| s.refresh_failed.is_none());
    assert!(rt.find("refresh-failed").is_none());
    assert_shows(&rt, &samples()[2]);
}

#[test]
fn a_sandbox_stopped_elsewhere_shows_stopped_when_the_window_comes_back() {
    static LISTED: Mutex<Vec<Sandbox>> = Mutex::new(Vec::new());
    fn current(_: &Path) -> Result<Vec<Sandbox>, String> {
        Ok(LISTED.lock().unwrap().clone())
    }
    *LISTED.lock().unwrap() = samples();

    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: current,
            create: create_ok,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    assert_eq!(
        text_of(&rt, "detail-sandbox/sandbox-status").as_deref(),
        Some("Running")
    );

    LISTED.lock().unwrap()[0].status = "stopped".into();
    focus_window(&mut rt);
    wait_until(&mut rt, |s| s.inventory.sandboxes()[0].status == "stopped");
    assert_eq!(
        text_of(&rt, "detail-sandbox/sandbox-status").as_deref(),
        Some("Stopped")
    );
    assert_eq!(
        text_of(&rt, &format!("{LONG_NAME}/sandbox-status")).as_deref(),
        Some("Stopped")
    );
}

#[test]
fn the_selection_survives_a_refresh_and_clears_when_its_sandbox_goes() {
    static LISTED: Mutex<Vec<Sandbox>> = Mutex::new(Vec::new());
    fn current(_: &Path) -> Result<Vec<Sandbox>, String> {
        Ok(LISTED.lock().unwrap().clone())
    }
    *LISTED.lock().unwrap() = samples();
    let third = samples()[3].clone();

    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: current,
            create: create_ok,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    click(&mut rt, &third.name);
    LISTED.lock().unwrap().push(Sandbox {
        name: "new-from-terminal".into(),
        ..Sandbox::default()
    });
    refresh_and_wait(&mut rt, |s| s.inventory.sandboxes().len() == 8);
    assert_shows(&rt, &third);
    assert!(
        rt.find("new-from-terminal").is_some(),
        "a sandbox created elsewhere appears"
    );

    LISTED.lock().unwrap().retain(|sb| sb.name != third.name);
    refresh_and_wait(&mut rt, |s| s.inventory.sandboxes().len() == 7);
    assert_eq!(
        rt.state.selected, None,
        "the removed sandbox isn't selected"
    );
    assert!(rt.find(&third.name).is_none());
    assert_eq!(
        text_of(&rt, "detail-empty").as_deref(),
        Some("No sandbox selected")
    );

    refresh_and_wait(&mut rt, |s| s.inventory.sandboxes().len() == 7);
    assert_eq!(
        rt.state.selected, None,
        "a later refresh doesn't pick a sandbox for you"
    );
}

#[test]
fn a_slow_older_listing_never_replaces_a_newer_one() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static HOLD_FIRST_REFRESH: Mutex<()> = Mutex::new(());
    static OLD_ANSWERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    fn old_then_new(_: &Path) -> Result<Vec<Sandbox>, String> {
        let call = CALLS.fetch_add(1, Ordering::SeqCst);
        let named = |name: &str| {
            Ok(vec![Sandbox {
                name: name.into(),
                ..Sandbox::default()
            }])
        };
        match call {
            0 => named("at-launch"),
            1 => {
                drop(HOLD_FIRST_REFRESH.lock().unwrap());
                OLD_ANSWERED.store(true, Ordering::SeqCst);
                named("old")
            }
            2 => named("new"),
            // A timed refresh after this would cover for a late answer that landed.
            _ => Err("not now".into()),
        }
    }

    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: old_then_new,
            create: create_ok,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    let hold = HOLD_FIRST_REFRESH.lock().unwrap();
    rt.update(|s, _| refresh(s));
    wait_until(&mut rt, |_| CALLS.load(Ordering::SeqCst) == 2);
    assert!(
        rt.find("at-launch").is_some(),
        "the list stays up while a refresh runs"
    );
    refresh_and_wait(&mut rt, |s| s.inventory.sandboxes()[0].name == "new");

    drop(hold);
    // The older answer is on its way once the listing returns; give it frames to land.
    wait_until(&mut rt, |_| OLD_ANSWERED.load(Ordering::SeqCst));
    assert_eq!(
        rt.state.inventory.sandboxes()[0].name,
        "new",
        "the older answer arrived later and was dropped"
    );
}

#[test]
fn only_the_latest_listing_lands_whatever_order_they_answer_in() {
    let mut rt = runtime((900.0, 600.0));
    rt.update(|s, _| {
        let named = |name: &str| {
            Ok(vec![Sandbox {
                name: name.into(),
                ..Sandbox::default()
            }])
        };
        let (older, newer) = (s.listings.next(), s.listings.next());
        assert!(listed(s, (newer, named("new"))));
        assert!(!listed(s, (older, named("old"))), "dropped");
    });
    assert_eq!(rt.state.inventory.sandboxes()[0].name, "new");
}

#[test]
fn a_list_that_keeps_failing_looks_for_sbx_again() {
    // sbx moved after launch: the path Pail found no longer runs.
    static CHECKS: AtomicUsize = AtomicUsize::new(0);
    fn check() -> Cli {
        let path = if CHECKS.fetch_add(1, Ordering::SeqCst) == 0 {
            "/old/sbx"
        } else {
            "/new/sbx"
        };
        Cli::Ready {
            path: path.into(),
            version: "v0.55.0".into(),
        }
    }
    fn list(sbx: &Path) -> Result<Vec<Sandbox>, String> {
        if sbx == Path::new("/old/sbx") {
            Err("Couldn't run /old/sbx: No such file or directory".into())
        } else {
            Ok(samples())
        }
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check,
            list,
            ..offline()
        },
    );
    wait_until(&mut rt, |s| matches!(s.inventory, Inventory::Failed(_)));
    click(&mut rt, "inventory-reload");
    wait_until(&mut rt, loaded);
    assert_eq!(
        rt.state.cli,
        Cli::Ready {
            path: "/new/sbx".into(),
            version: "v0.55.0".into()
        }
    );
    assert_eq!(rt.state.inventory.sandboxes().len(), samples().len());
}

#[test]
fn coming_back_after_installing_the_cli_finds_it() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn installed_meanwhile() -> Cli {
        if CALLS.fetch_add(1, Ordering::SeqCst) == 0 {
            Cli::Missing
        } else {
            sample_ready()
        }
    }

    let mut rt = launch((900.0, 600.0), installed_meanwhile);
    wait_for(&mut rt, |cli| *cli == Cli::Missing);
    focus_window(&mut rt);
    wait_until(&mut rt, loaded);
    assert_shows(&rt, &samples()[0]);
}
