//! Getting back to work after a setup failure: signed out of Docker, a daemon that didn't start,
//! and a workspace folder that moved. A missing CLI is in listing.rs.

use super::*;
use std::sync::atomic::AtomicBool;

/// What v0.55.0's `sbx ls` says when signed out.
const SIGNED_OUT: &str = "error: not signed in to Docker\n  try: sbx login";

#[test]
fn signed_out_offers_sign_in_and_coming_back_lists() {
    static SIGNED_IN: AtomicBool = AtomicBool::new(false);
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        if SIGNED_IN.load(Ordering::SeqCst) {
            Ok(samples())
        } else {
            Err(SIGNED_OUT.into())
        }
    }
    let mut rt = launch_with((900.0, 600.0), Backend { list, ..offline() });
    wait_until(&mut rt, |s| matches!(s.inventory, Inventory::Failed(_)));
    let dir = scripts_dir(&mut rt, "docker-sign-in");
    assert_eq!(
        text_of(&rt, "inventory/title").as_deref(),
        Some("Sign in to Docker")
    );

    click(&mut rt, "inventory-sign-in");
    let script = dir.join("Sign_in_to_Docker.command");
    assert_eq!(opened_paths(&mut rt), std::slice::from_ref(&script));
    let written = std::fs::read_to_string(&script).unwrap();
    assert!(
        written.contains("\n/opt/homebrew/bin/sbx login\n"),
        "{written}"
    );
    assert!(
        written.contains("read _"),
        "stays open to show how it went: {written}"
    );

    // Signed in in Terminal, then back to Pail.
    SIGNED_IN.store(true, Ordering::SeqCst);
    focus_window(&mut rt);
    wait_until(&mut rt, loaded);
    assert_shows(&rt, &samples()[0]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn signing_out_replaces_the_list_but_other_failures_leave_it_up() {
    static ANSWER: Mutex<Option<&str>> = Mutex::new(None);
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        match *ANSWER.lock().unwrap() {
            Some(error) => Err(error.into()),
            None => Ok(samples()),
        }
    }
    let mut rt = launch_with((900.0, 600.0), Backend { list, ..offline() });
    wait_until(&mut rt, loaded);

    *ANSWER.lock().unwrap() = Some("sbx ls didn't finish within 15 seconds.");
    refresh_and_wait(&mut rt, |s| s.refresh_failed.is_some());
    assert_eq!(
        rt.state.inventory.sandboxes().len(),
        samples().len(),
        "a passing failure leaves the list up"
    );

    *ANSWER.lock().unwrap() = Some(SIGNED_OUT);
    refresh_and_wait(&mut rt, |s| matches!(s.inventory, Inventory::Failed(_)));
    assert!(
        rows(&rt.state).is_empty(),
        "none of them can be used signed out"
    );
    assert_eq!(rt.state.selected, None);
    assert_eq!(
        text_of(&rt, "inventory/title").as_deref(),
        Some("Sign in to Docker")
    );
}

#[test]
fn a_daemon_that_didnt_start_offers_diagnostics_and_retry() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static STARTED: AtomicBool = AtomicBool::new(false);
    const FAILED: &str =
        "error: start daemon: the startup deadline passed before the daemon could be started";
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        if STARTED.load(Ordering::SeqCst) {
            Ok(samples())
        } else {
            Err(FAILED.into())
        }
    }
    let mut rt = launch_with((900.0, 600.0), Backend { list, ..offline() });
    wait_until(&mut rt, |s| matches!(s.inventory, Inventory::Failed(_)));
    let dir = scripts_dir(&mut rt, "diagnose");
    assert_eq!(
        text_of(&rt, "inventory/title").as_deref(),
        Some("Docker Sandboxes didn't start")
    );
    assert_eq!(
        text_of(&rt, "inventory/code").as_deref(),
        Some(FAILED),
        "what sbx said"
    );

    click(&mut rt, "inventory-diagnose");
    let script = dir.join("Diagnose_Docker_Sandboxes.command");
    assert_eq!(opened_paths(&mut rt), std::slice::from_ref(&script));
    assert!(
        std::fs::read_to_string(&script)
            .unwrap()
            .contains("\n/opt/homebrew/bin/sbx diagnose\n")
    );

    // Retry asks again; still failing, the card stays.
    let before = CALLS.load(Ordering::SeqCst);
    click(&mut rt, "inventory-reload");
    wait_until(&mut rt, |s| {
        !s.listing && CALLS.load(Ordering::SeqCst) > before
    });
    assert_eq!(
        text_of(&rt, "inventory/title").as_deref(),
        Some("Docker Sandboxes didn't start")
    );

    STARTED.store(true, Ordering::SeqCst);
    click(&mut rt, "inventory-reload");
    wait_until(&mut rt, loaded);
    assert_shows(&rt, &samples()[0]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_moved_workspace_says_so_and_opens_again_once_its_back() {
    static MISSING: AtomicBool = AtomicBool::new(true);
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        let missing = MISSING.load(Ordering::SeqCst);
        Ok(samples()
            .into_iter()
            .map(|sb| Sandbox {
                workspace_missing: missing && sb.name == "codex-pail",
                ..sb
            })
            .collect())
    }
    let mut rt = launch_with((900.0, 600.0), Backend { list, ..offline() });
    wait_until(&mut rt, loaded);
    let dir = scripts_dir(&mut rt, "moved-workspace");
    assert!(
        rt.find("detail-workspace-missing").is_none(),
        "only the moved one says so"
    );

    click(&mut rt, "codex-pail");
    assert_eq!(
        text_of(&rt, "detail-workspace-missing/title").as_deref(),
        Some("Workspace folder is missing")
    );
    assert_eq!(
        text_of(&rt, "detail-workspace/value").as_deref(),
        Some("/Users/dev/code/pail"),
        "where it was"
    );
    assert!(
        rt.find("detail-remove").is_some(),
        "Remove… is the other way out"
    );
    click(&mut rt, "detail-open");
    rt.update(open_session);
    assert!(opened_paths(&mut rt).is_empty(), "sbx run would refuse it");

    // Moved back.
    MISSING.store(false, Ordering::SeqCst);
    refresh_and_wait(&mut rt, |s| !s.listing);
    assert!(rt.find("detail-workspace-missing").is_none());
    click(&mut rt, "detail-open");
    assert_eq!(opened_paths(&mut rt).len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}
