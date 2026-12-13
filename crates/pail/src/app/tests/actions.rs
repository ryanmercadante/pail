//! Opening, stopping and removing a sandbox.

use super::*;
use std::sync::atomic::AtomicBool;

#[test]
fn open_in_terminal_runs_sbx_for_the_selected_sandbox() {
    let mut rt = runtime((900.0, 600.0));
    let dir = scripts_dir(&mut rt, "open");
    let sbx = Path::new("/opt/homebrew/bin/sbx");

    click(&mut rt, "detail-open");
    let script = dir.join(format!("{LONG_NAME}.command"));
    assert_eq!(
        opened_paths(&mut rt),
        std::slice::from_ref(&script),
        "a running sandbox"
    );
    assert_eq!(
        std::fs::read_to_string(&script).unwrap(),
        session::job_script(&session::Job::agent(sbx, &samples()[0]))
    );

    // A stopped one, which sbx run starts.
    let later = clock(&mut rt) + OPEN_COOLDOWN;
    step_to(&mut rt, later);
    click(&mut rt, "codex-pail");
    click(&mut rt, "detail-open");
    let script = dir.join("codex-pail.command");
    assert_eq!(
        opened_paths(&mut rt),
        std::slice::from_ref(&script),
        "a stopped sandbox"
    );
    assert!(std::fs::read_to_string(&script).unwrap().ends_with("cd -- /Users/dev/code/pail 2>/dev/null || cd\nexec /opt/homebrew/bin/sbx run --name codex-pail\n"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn open_shell_runs_bash_in_the_selected_sandbox_beside_its_agent() {
    let mut rt = runtime((900.0, 600.0));
    let dir = scripts_dir(&mut rt, "shell");
    assert_eq!(
        text_of(&rt, "detail-shell/label").as_deref(),
        Some("Open Shell")
    );

    click(&mut rt, "detail-shell");
    assert_eq!(
        text_of(&rt, "detail-shell/label").as_deref(),
        Some("Opening…"),
        "the button pressed says so"
    );
    assert_eq!(
        text_of(&rt, "detail-open/label").as_deref(),
        Some("Open in Terminal")
    );
    let script = dir.join(format!("{LONG_NAME}_shell.command"));
    assert_eq!(opened_paths(&mut rt), std::slice::from_ref(&script));
    assert!(
        std::fs::read_to_string(&script)
            .unwrap()
            .ends_with(&format!(
                "exec /opt/homebrew/bin/sbx exec -it -- {LONG_NAME} bash -l\n"
            ))
    );

    // A shell sandbox's Open is a shell already.
    click(&mut rt, "shell-scratch");
    assert!(rt.find("detail-shell").is_none());
    assert!(rt.find("detail-open").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opening_lists_again_soon_though_pail_is_behind_terminal() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn counted(_: &Path) -> Result<Vec<Sandbox>, String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(samples())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: counted,
            create: create_ok,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    let dir = scripts_dir(&mut rt, "open-refresh");
    // Behind other windows, after the refresh already due, the next is 30 s off.
    rt.window_focus(false);
    let due = rt.state.next_poll;
    step_to(&mut rt, due + 0.1);
    wait_until(&mut rt, |s| !s.listing);

    rt.update(open_session);
    assert_eq!(opened_paths(&mut rt).len(), 1);
    let (before, opened_at) = (CALLS.load(Ordering::SeqCst), clock(&mut rt));
    assert!(
        rt.state.next_poll - opened_at < POLL_BEHIND / 2.0,
        "the next refresh moved up"
    );
    step_to(&mut rt, opened_at + OPEN_REFRESH + 0.1);
    wait_until(&mut rt, |s| !s.listing);
    assert_eq!(
        CALLS.load(Ordering::SeqCst),
        before + 1,
        "listed again within {OPEN_REFRESH} s, not {POLL_BEHIND}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_double_click_opens_one_terminal_window() {
    let mut rt = runtime((900.0, 600.0));
    let dir = scripts_dir(&mut rt, "open-twice");
    // Two presses a frame apart, then ⌘O.
    let (x, y) = rt.find("detail-open").unwrap();
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    rt.update(open_session);
    settle(&mut rt);
    assert!(rt.state.opening_until.is_some());
    assert_eq!(
        text_of(&rt, "detail-open/label").as_deref(),
        Some("Opening…")
    );
    assert_eq!(opened_paths(&mut rt).len(), 1);

    let later = clock(&mut rt) + OPEN_COOLDOWN + 0.1;
    step_to(&mut rt, later);
    settle(&mut rt);
    assert_eq!(
        text_of(&rt, "detail-open/label").as_deref(),
        Some("Open in Terminal"),
        "ready again after a moment"
    );
    click(&mut rt, "detail-open");
    assert_eq!(
        opened_paths(&mut rt).len(),
        1,
        "a later press opens another window"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_script_that_cant_be_written_says_so_on_its_sandbox() {
    let mut rt = runtime((900.0, 600.0));
    let dir = scripts_dir(&mut rt, "open-blocked");
    // A file where the folder should be.
    std::fs::write(&dir, "").unwrap();
    click(&mut rt, "detail-open");
    assert!(opened_paths(&mut rt).is_empty());
    let shown = text_of(&rt, "detail-open-error").unwrap_or_default();
    assert!(
        shown.starts_with("Couldn't write the script for Terminal:"),
        "{shown}"
    );

    click(&mut rt, "codex-pail");
    assert!(
        rt.find("detail-open-error").is_none(),
        "only on the sandbox it failed for"
    );
    click(&mut rt, LONG_NAME);
    assert!(rt.find("detail-open-error").is_some());
    let _ = std::fs::remove_file(&dir);
}

#[test]
fn open_in_terminal_needs_a_selected_sandbox() {
    let mut rt = runtime((900.0, 600.0));
    let dir = scripts_dir(&mut rt, "open-none");
    rt.update(|s, _| s.selected = None);
    rt.update(open_session);
    assert!(opened_paths(&mut rt).is_empty());
    assert!(!dir.exists(), "nothing written");
}

#[test]
fn stop_runs_sbx_then_shows_the_sandbox_stopped_and_open_starts_it_again() {
    static STOPPED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    fn stop(_: &Path, name: &str) -> Result<(), String> {
        STOPPED.lock().unwrap().push(name.into());
        Ok(())
    }
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        Ok(samples_with_stopped(&STOPPED.lock().unwrap()))
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            list,
            stop,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    let dir = scripts_dir(&mut rt, "stop");
    assert_eq!(text_of(&rt, "detail-stop/label").as_deref(), Some("Stop"));

    click(&mut rt, "detail-stop");
    wait_until(&mut rt, |s| s.stopping.is_empty());
    assert_eq!(*STOPPED.lock().unwrap(), [LONG_NAME]);
    assert_eq!(
        status_of(&rt.state, LONG_NAME).as_deref(),
        Some("stopped"),
        "listed again after stopping"
    );
    assert!(rt.find("detail-stop").is_none(), "nothing left to stop");
    assert_eq!(
        text_of(&rt, "detail-open/label").as_deref(),
        Some("Start in Terminal")
    );

    // Open starts it again: sbx run does that.
    click(&mut rt, "detail-open");
    let script = dir.join(format!("{LONG_NAME}.command"));
    assert_eq!(opened_paths(&mut rt), std::slice::from_ref(&script));
    assert!(
        std::fs::read_to_string(&script)
            .unwrap()
            .ends_with(&format!(
                "exec /opt/homebrew/bin/sbx run --name {LONG_NAME}\n"
            ))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn while_stopping_stop_and_open_wait() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static RELEASE: Mutex<bool> = Mutex::new(false);
    fn stop(_: &Path, _: &str) -> Result<(), String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        while !*RELEASE.lock().unwrap() {
            std::thread::sleep(Duration::from_millis(2))
        }
        Ok(())
    }
    let mut rt = launch_with((900.0, 600.0), Backend { stop, ..offline() });
    wait_until(&mut rt, loaded);
    let dir = scripts_dir(&mut rt, "stop-twice");

    // Two presses a frame apart, then the menu.
    let (x, y) = rt.find("detail-stop").unwrap();
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    rt.update(stop_sandbox);
    settle(&mut rt);
    assert_eq!(CALLS.load(Ordering::SeqCst), 1, "stopped once");
    assert_eq!(
        text_of(&rt, "detail-stop/label").as_deref(),
        Some("Stopping…")
    );
    assert_eq!(
        text_of(&rt, "detail-sandbox/sandbox-status").as_deref(),
        Some("Stopping")
    );
    assert_eq!(
        text_of(&rt, &format!("{LONG_NAME}/sandbox-status")).as_deref(),
        Some("Stopping"),
        "the sidebar says so too"
    );

    // Open is greyed out, and ⌘O waits too.
    click(&mut rt, "detail-open");
    rt.update(open_session);
    assert!(
        opened_paths(&mut rt).is_empty(),
        "not opened while stopping"
    );

    *RELEASE.lock().unwrap() = true;
    wait_until(&mut rt, |s| s.stopping.is_empty());
    click(&mut rt, "detail-open");
    assert_eq!(opened_paths(&mut rt).len(), 1, "opens once stopped");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stopping_closes_the_rex_session_pail_opened_and_open_waits_for_it() {
    static CLOSED: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());
    static REFUSE: Mutex<bool> = Mutex::new(false);
    static HOLD_CLOSE: Mutex<()> = Mutex::new(());
    fn close(rex: &Path, session: &str) -> Result<(), String> {
        let _wait = HOLD_CLOSE.lock().unwrap();
        CLOSED
            .lock()
            .unwrap()
            .push((rex.to_owned(), session.into()));
        Ok(())
    }
    fn stop(_: &Path, _: &str) -> Result<(), String> {
        if *REFUSE.lock().unwrap() {
            Err("error: sandboxd is not running".into())
        } else {
            Ok(())
        }
    }
    fn rex() -> Option<Rex> {
        Some(Rex {
            app: "/Applications/Rex.app".into(),
            cli: "/Applications/Rex.app/rex".into(),
        })
    }
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        Ok(samples_with_running(&["opencode-website"]))
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            list,
            stop,
            find_rex: rex,
            close_rex_session: close,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    let dir = scripts_dir(&mut rt, "stop-rex");
    rt.update(|s, _| s.open_in = OpenIn::Terminal);

    // Never opened in Rex by Pail: a session with its name isn't Pail's to close.
    click(&mut rt, "detail-stop");
    wait_until(&mut rt, |s| s.stopping.is_empty());
    assert!(CLOSED.lock().unwrap().is_empty());

    // Opened in Rex: Pail keeps the session's ID.
    rt.update(|s, _| {
        s.rex_sessions
            .insert("opencode-website".into(), "session:mine".into());
    });
    click(&mut rt, "opencode-website");
    *REFUSE.lock().unwrap() = true;
    click(&mut rt, "detail-stop");
    wait_until(&mut rt, |s| {
        s.stopping.is_empty() && s.stop_failed.is_some()
    });
    assert!(
        CLOSED.lock().unwrap().is_empty(),
        "a failed stop leaves it running, and its session"
    );

    *REFUSE.lock().unwrap() = false;
    let hold = HOLD_CLOSE.lock().unwrap();
    click(&mut rt, "detail-stop");
    settle(&mut rt);
    assert_eq!(
        text_of(&rt, "detail-stop/label").as_deref(),
        Some("Stopping…"),
        "still stopping while the session closes"
    );
    rt.update(open_session);
    assert!(
        opened_paths(&mut rt).is_empty(),
        "Open can't add a tab to a session that's closing"
    );
    drop(hold);
    wait_until(&mut rt, |s| s.stopping.is_empty());
    assert_eq!(
        *CLOSED.lock().unwrap(),
        [(
            PathBuf::from("/Applications/Rex.app/rex"),
            "session:mine".to_owned()
        )]
    );
    assert!(!rt.state.rex_sessions.contains_key("opencode-website"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn opening_in_rex_keeps_the_session_for_stop() {
    let dir = std::env::temp_dir().join(format!("pail test {}-rex-keeps", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cli = dir.join("rex");
    std::fs::write(&cli, "#!/bin/sh\ncase \"$1\" in\n  ls) echo '{\"sessions\":[]}' ;;\n  new) echo '{\"session_id\":\"session:fresh\"}' ;;\n  client) echo '{\"clients\":[]}' ;;\nesac\n").unwrap();
    std::fs::set_permissions(&cli, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut rt = runtime((900.0, 600.0));
    let rex = Rex {
        app: dir.join("Rex.app"),
        cli,
    };
    rt.update(move |s, _| {
        s.rex = Some(rex.clone());
        s.open_in = OpenIn::Rex;
    });
    click(&mut rt, "detail-open");
    assert_eq!(opened_paths(&mut rt), [dir.join("Rex.app")]);
    assert_eq!(
        rt.state.rex_sessions.get(LONG_NAME).map(String::as_str),
        Some("session:fresh")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Rex can take longer than Open's cooldown to answer. Open stays disabled until it does, so a
/// second press doesn't open a second session, and so does Stop, which couldn't yet close the
/// session it's going into.
#[test]
fn open_waits_for_a_slow_rex_past_its_cooldown() {
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        Ok(samples_with_running(&[LONG_NAME]))
    }
    let dir = std::env::temp_dir().join(format!("pail test {}-rex-slow", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let cli = dir.join("rex");
    let script = format!(
        "#!/bin/sh\ncase \"$1\" in\n  ls) echo '{{\"sessions\":[]}}' ;;\n  new) echo new >> '{0}/calls'; while [ ! -f '{0}/go' ]; do sleep 0.05; done; echo '{{\"session_id\":\"session:slow\"}}' ;;\n  client) echo '{{\"clients\":[]}}' ;;\nesac\n",
        dir.display()
    );
    std::fs::write(&cli, script).unwrap();
    std::fs::set_permissions(&cli, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let mut rt = launch_with((900.0, 600.0), Backend { list, ..offline() });
    wait_until(&mut rt, loaded);
    let rex = Rex {
        app: dir.join("Rex.app"),
        cli,
    };
    rt.update(move |s, _| {
        s.rex = Some(rex.clone());
        s.open_in = OpenIn::Rex;
    });
    click(&mut rt, "detail-open");
    wait_until(&mut rt, |s| s.opening_until.is_none());
    let on = menu::enabled(&rt.state);
    assert!(
        !on.open && !on.shell && !on.stop,
        "the cooldown's over, but Rex hasn't answered"
    );
    rt.update(open_session);
    rt.update(open_shell);
    settle(&mut rt);

    std::fs::write(dir.join("go"), "").unwrap();
    wait_until(&mut rt, |s| s.launching.is_none());
    assert_eq!(
        std::fs::read_to_string(dir.join("calls")).unwrap(),
        "new\n",
        "one session"
    );
    assert_eq!(
        rt.state.rex_sessions.get(LONG_NAME).map(String::as_str),
        Some("session:slow")
    );
    let on = menu::enabled(&rt.state);
    assert!(on.open && on.stop);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_stop_says_why_on_its_sandbox_and_lists_again() {
    static LISTS: AtomicUsize = AtomicUsize::new(0);
    fn counted(_: &Path) -> Result<Vec<Sandbox>, String> {
        LISTS.fetch_add(1, Ordering::SeqCst);
        Ok(samples())
    }
    fn refuse(_: &Path, _: &str) -> Result<(), String> {
        Err("error: sandboxd is not running".into())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            list: counted,
            stop: refuse,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    wait_until(&mut rt, |s| !s.listing);
    let before = LISTS.load(Ordering::SeqCst);

    click(&mut rt, "detail-stop");
    wait_until(&mut rt, |s| s.stopping.is_empty());
    assert_eq!(
        text_of(&rt, "detail-stop-error").as_deref(),
        Some("error: sandboxd is not running")
    );
    assert!(
        LISTS.load(Ordering::SeqCst) > before,
        "listed again to show what's so"
    );
    assert_eq!(
        text_of(&rt, "detail-stop/label").as_deref(),
        Some("Stop"),
        "still running, so Stop is back"
    );

    click(&mut rt, "opencode-website");
    assert!(
        rt.find("detail-stop-error").is_none(),
        "only on the sandbox it failed for"
    );
    click(&mut rt, LONG_NAME);
    assert!(rt.find("detail-stop-error").is_some());
}

#[test]
fn only_a_running_sandbox_can_be_stopped() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn stop(_: &Path, _: &str) -> Result<(), String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    let mut rt = launch_with((900.0, 600.0), Backend { stop, ..offline() });
    wait_until(&mut rt, loaded);
    for name in ["codex-pail", "opencode-website", "copilot-data-pipeline"] {
        click(&mut rt, name);
        assert!(rt.find("detail-stop").is_none(), "{name} has no Stop");
        rt.update(stop_sandbox);
        settle(&mut rt);
    }
    rt.update(|s, _| s.selected = None);
    rt.update(stop_sandbox);
    settle(&mut rt);
    assert_eq!(
        CALLS.load(Ordering::SeqCst),
        0,
        "the menu does nothing either"
    );
}

#[test]
fn remove_asks_for_the_name_then_removes_only_that_sandbox() {
    static REMOVED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    fn remove(_: &Path, name: &str) -> Result<(), String> {
        REMOVED.lock().unwrap().push(name.into());
        Ok(())
    }
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        Ok(samples()
            .into_iter()
            .filter(|sb| !REMOVED.lock().unwrap().contains(&sb.name))
            .collect())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            list,
            remove,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    ask_to_remove(&mut rt, "codex-pail");
    assert_eq!(
        text_of(&rt, "remove-kept").as_deref(),
        Some("The files in /Users/dev/code/pail stay on your Mac.")
    );

    // Not until the name is typed exactly.
    click(&mut rt, "remove-confirm");
    rt.paste("codex-pai");
    settle(&mut rt);
    click(&mut rt, "remove-confirm");
    rt.update(remove_sandbox);
    settle(&mut rt);
    assert!(
        REMOVED.lock().unwrap().is_empty(),
        "nothing removed before the name matches"
    );

    rt.paste("l");
    settle(&mut rt);
    click(&mut rt, "remove-confirm");
    wait_until(&mut rt, |s| s.removal().is_none() && !s.listing);
    assert_eq!(*REMOVED.lock().unwrap(), ["codex-pail"]);
    assert!(rt.find("codex-pail").is_none(), "gone from the list");
    assert_eq!(
        rt.state.inventory.sandboxes().len(),
        samples().len() - 1,
        "only that one"
    );
    assert_eq!(rt.state.selected, None);
}

/// The dialog opened for a stopped sandbox, but it started since, from a terminal, say. Remove
/// doesn't remove it running.
#[test]
fn remove_leaves_a_sandbox_that_started_since_the_dialog_opened() {
    static STARTED: AtomicBool = AtomicBool::new(false);
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn remove(_: &Path, _: &str) -> Result<(), String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        let mut list = samples();
        if STARTED.load(Ordering::SeqCst) {
            for sb in list.iter_mut().filter(|sb| sb.name == "codex-pail") {
                sb.status = "running".into();
            }
        }
        Ok(list)
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            list,
            remove,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    ask_to_remove(&mut rt, "codex-pail");
    rt.paste("codex-pail");
    settle(&mut rt);
    STARTED.store(true, Ordering::SeqCst);
    click(&mut rt, "remove-confirm");
    wait_until(&mut rt, |s| {
        s.removal().is_some_and(|r| !r.removing) && !s.listing
    });
    settle(&mut rt);
    assert_eq!(CALLS.load(Ordering::SeqCst), 0, "sbx rm never ran");
    assert_eq!(
        rt.state.removal().and_then(|r| r.error.as_deref()),
        Some("codex-pail is running now. Stop it first, then remove it.")
    );
    assert!(rt.find("remove-error").is_some(), "the dialog says why");
}

#[test]
fn cancel_or_esc_keeps_the_sandbox() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn remove(_: &Path, _: &str) -> Result<(), String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            remove,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    ask_to_remove(&mut rt, "codex-pail");
    rt.paste("codex-pail");
    settle(&mut rt);
    click(&mut rt, "remove-cancel");
    assert!(rt.state.removal().is_none());

    ask_to_remove(&mut rt, "codex-pail");
    assert_eq!(
        rt.state.removal().unwrap().typed.text,
        "",
        "a new confirmation starts empty"
    );
    rt.paste("codex-pail");
    press(&mut rt, Key::Escape);
    assert!(
        rt.state.removal().is_none(),
        "Esc closes it, even from the name field"
    );
    assert_eq!(CALLS.load(Ordering::SeqCst), 0);
    assert!(rt.find("codex-pail").is_some());
    assert_eq!(rt.state.selected.as_deref(), Some("codex-pail"));
}

#[test]
fn while_removing_it_removes_once_and_waits() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static HOLD: Mutex<()> = Mutex::new(());
    fn remove(_: &Path, _: &str) -> Result<(), String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        drop(HOLD.lock());
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            remove,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    let dir = scripts_dir(&mut rt, "remove-open");
    ask_to_remove(&mut rt, "codex-pail");
    rt.paste("codex-pail");
    settle(&mut rt);

    let hold = HOLD.lock().unwrap();
    let (x, y) = rt.find("remove-confirm").unwrap();
    for _ in 0..2 {
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }
    rt.update(remove_sandbox);
    settle(&mut rt);
    assert_eq!(
        text_of(&rt, "remove-confirm/label").as_deref(),
        Some("Removing…")
    );
    press(&mut rt, Key::Escape);
    click(&mut rt, "remove-cancel");
    assert!(
        rt.state.removal().is_some(),
        "it can't be closed while sbx rm runs"
    );
    rt.update(open_session);
    rt.update(new_sandbox);
    rt.update(open_settings);
    settle(&mut rt);
    assert!(
        opened_paths(&mut rt).is_empty(),
        "⌘O doesn't start the sandbox being removed"
    );
    assert!(
        !rt.state.draft().is_some() && !rt.state.settings_open(),
        "no other dialog over it"
    );

    drop(hold);
    wait_until(&mut rt, |s| s.removal().is_none());
    assert_eq!(CALLS.load(Ordering::SeqCst), 1, "removed once");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_removal_says_why_and_keeps_the_dialog() {
    static LISTS: AtomicUsize = AtomicUsize::new(0);
    fn counted(_: &Path) -> Result<Vec<Sandbox>, String> {
        LISTS.fetch_add(1, Ordering::SeqCst);
        Ok(samples())
    }
    fn refuse(_: &Path, _: &str) -> Result<(), String> {
        Err("error: sandboxd is not running".into())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            list: counted,
            remove: refuse,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    wait_until(&mut rt, |s| !s.listing);
    ask_to_remove(&mut rt, "codex-pail");
    rt.paste("codex-pail");
    settle(&mut rt);
    // No timed refresh during this, so any listing is the one after the failure.
    rt.update(|s, tx| s.next_poll = tx.clock() + 1e6);
    let before = LISTS.load(Ordering::SeqCst);
    click(&mut rt, "remove-confirm");
    wait_until(&mut rt, |s| s.removal().is_some_and(|r| r.error.is_some()));
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("error: sandboxd is not running")),
        "sbx's error is shown"
    );
    assert_eq!(
        text_of(&rt, "remove-confirm/label").as_deref(),
        Some("Remove"),
        "ready to try again"
    );
    wait_until(&mut rt, |_| LISTS.load(Ordering::SeqCst) > before);
    assert!(rt.find("codex-pail").is_some());
}

#[test]
fn only_a_stopped_sandbox_can_be_removed() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn remove(_: &Path, _: &str) -> Result<(), String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            remove,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    for name in [LONG_NAME, "opencode-website", "copilot-data-pipeline"] {
        click(&mut rt, name);
        assert!(rt.find("detail-remove").is_none(), "{name} has no Remove");
        rt.update(ask_remove);
        assert!(
            rt.state.removal().is_none(),
            "the menu does nothing for {name}"
        );
    }
    // Not over the New Sandbox form either.
    click(&mut rt, "codex-pail");
    rt.update(new_sandbox);
    rt.update(ask_remove);
    assert!(rt.state.removal().is_none());
    assert_eq!(CALLS.load(Ordering::SeqCst), 0);
}

#[test]
fn open_in_rex_opens_the_sandboxs_session_and_brings_rex_forward() {
    let mut rt = runtime((900.0, 600.0));
    let dir = scripts_dir(&mut rt, "rex");
    std::fs::create_dir_all(&dir).unwrap();
    // A stand-in rex that logs its arguments and knows no sessions yet.
    let log = dir.join("calls.log");
    let cli = dir.join("rex");
    std::fs::write(&cli, format!("#!/bin/sh\nfor a in \"$@\"; do printf '%s|' \"$a\"; done >> '{}'\necho >> '{}'\ncase \"$1\" in\n  ls) echo '{{\"sessions\":[]}}' ;;\n  new) echo '{{\"session_id\":\"session:new\"}}' ;;\n  client) echo '{{\"clients\":[]}}' ;;\nesac\n", log.display(), log.display())).unwrap();
    std::fs::set_permissions(&cli, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let app = dir.join("Rex.app");
    rt.update(|s, _| {
        s.rex = Some(Rex {
            app: app.clone(),
            cli: cli.clone(),
        });
        s.open_in = OpenIn::Rex;
    });
    click(&mut rt, "codex-pail");
    click(&mut rt, "detail-open");
    assert_eq!(
        opened_paths(&mut rt),
        std::slice::from_ref(&app),
        "Rex comes to the front"
    );
    let calls = std::fs::read_to_string(&log).unwrap();
    assert!(calls.contains("new|--cwd|"), "{calls}");
    assert!(
        calls.contains(
            "|--window|codex-pail|--json|codex-pail|--|/opt/homebrew/bin/sbx|run|--name|codex-pail|"
        ),
        "{calls}"
    );
    assert!(
        !dir.join("codex-pail.command").exists(),
        "no Terminal script"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_rex_failure_says_so_on_its_sandbox() {
    let mut rt = runtime((900.0, 600.0));
    let dir = scripts_dir(&mut rt, "rex-fails");
    std::fs::create_dir_all(&dir).unwrap();
    let cli = dir.join("rex");
    std::fs::write(
        &cli,
        "#!/bin/sh\necho 'error: no Rex server is running' >&2\nexit 1\n",
    )
    .unwrap();
    std::fs::set_permissions(&cli, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    rt.update(|s, _| {
        s.rex = Some(Rex {
            app: dir.join("Rex.app"),
            cli: cli.clone(),
        });
        s.open_in = OpenIn::Rex;
    });
    click(&mut rt, "detail-open");
    assert!(opened_paths(&mut rt).is_empty());
    assert_eq!(
        text_of(&rt, "detail-open-error").as_deref(),
        Some("Rex didn't open the session: error: no Rex server is running")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_menu_bar_cant_open_or_stop_a_sandbox_behind_a_dialog() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn stop(_: &Path, _: &str) -> Result<(), String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    let mut rt = launch_with((900.0, 600.0), Backend { stop, ..offline() });
    wait_until(&mut rt, loaded);
    let dir = scripts_dir(&mut rt, "menu-behind-dialog");
    type Opener = (&'static str, &'static str, fn(&mut State, &mut Tx));
    // Running behind New Sandbox and Settings; stopped behind Remove, where ⌘O would start it.
    let dialogs: [Opener; 3] = [
        ("New Sandbox", LONG_NAME, new_sandbox),
        ("Settings", LONG_NAME, open_settings),
        ("Remove", "codex-pail", ask_remove),
    ];
    for (dialog, name, open) in dialogs {
        click(&mut rt, name);
        rt.update(open);
        settle(&mut rt);
        assert!(rt.state.modal.is_open(), "{dialog} opened");
        rt.update(open_session);
        rt.update(stop_sandbox);
        settle(&mut rt);
        assert!(rt.state.stopping.is_empty(), "not stopping behind {dialog}");
        rt.update(|s, _| s.modal.close());
        settle(&mut rt);
    }
    assert!(
        opened_paths(&mut rt).is_empty(),
        "nothing opened behind a dialog"
    );
    assert_eq!(
        CALLS.load(Ordering::SeqCst),
        0,
        "nothing stopped behind a dialog"
    );

    // With the dialogs closed, the same commands work.
    click(&mut rt, LONG_NAME);
    rt.update(open_session);
    assert_eq!(opened_paths(&mut rt).len(), 1);
    rt.update(stop_sandbox);
    wait_until(&mut rt, |s| s.stopping.is_empty());
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
