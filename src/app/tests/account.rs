//! The OpenAI account in Settings ▸ Accounts.

use super::*;

#[test]
fn without_sbx_settings_says_the_account_needs_it() {
    let mut rt = launch((900.0, 600.0), || Cli::Missing);
    wait_for(&mut rt, |cli| *cli == Cli::Missing);
    rt.update(open_settings);
    settle(&mut rt);
    click(&mut rt, "settings-nav-accounts");
    assert_eq!(
        text_of(&rt, "account-status").as_deref(),
        Some("Needs sbx, which Pail can't find or run.")
    );
    assert!(rt.find("account-sign-in").is_none());
}

#[test]
fn settings_saves_an_api_key_through_sbx_and_forgets_it() {
    static STORED: Mutex<Option<String>> = Mutex::new(None);
    static SAVED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    fn openai(_: &Path) -> Result<Option<String>, String> {
        Ok(STORED.lock().unwrap().clone())
    }
    fn save(_: &Path, key: &str) -> Result<(), String> {
        SAVED.lock().unwrap().push(key.to_owned());
        *STORED.lock().unwrap() = Some("service".into());
        Ok(())
    }
    fn remove(_: &Path) -> Result<(), String> {
        *STORED.lock().unwrap() = None;
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            openai,
            save_key: save,
            remove_account: remove,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_settings_checked(&mut rt);
    assert_eq!(
        text_of(&rt, "account-status").as_deref(),
        Some("Not set up. Codex starts signed out.")
    );
    assert!(
        rt.find("account-key").is_none(),
        "no key field until Use API Key…"
    );

    click(&mut rt, "account-use-key");
    assert!(rt.find("account-use-key").is_none() && rt.find("account-sign-in").is_none());
    rt.paste("  sk-test 123\n");
    settle(&mut rt);
    click(&mut rt, "account-key-save");
    assert!(
        rt.state.key_entry.is_none(),
        "the typed key is dropped as it goes to sbx"
    );
    wait_until(&mut rt, |s| {
        !s.account_busy && s.openai == Account::Stored("service".into())
    });
    assert_eq!(*SAVED.lock().unwrap(), ["sk-test 123"], "trimmed");
    assert_eq!(
        text_of(&rt, "account-status").as_deref(),
        Some("API key saved")
    );
    assert!(rt.find("account-key").is_none());

    click(&mut rt, "account-remove");
    wait_until(&mut rt, |s| !s.account_busy && s.openai == Account::Missing);
    assert!(rt.find("account-use-key").is_some(), "offers setup again");
    assert!(rt.find("account-error").is_none());
}

#[test]
fn a_key_sbx_refuses_says_why_and_a_blank_one_isnt_sent() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn refuse(_: &Path, _: &str) -> Result<(), String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        Err("sbx secret set didn't work: error: keychain is locked".into())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            save_key: refuse,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_settings_checked(&mut rt);
    click(&mut rt, "account-use-key");
    rt.paste("   ");
    settle(&mut rt);
    click(&mut rt, "account-key-save");
    press(&mut rt, Key::Enter);
    assert_eq!(CALLS.load(Ordering::SeqCst), 0, "nothing to save");
    assert!(rt.state.key_entry.is_some());

    rt.paste("sk-test");
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, |s| !s.account_busy && s.account_error.is_some());
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(
        text_of(&rt, "account-error").as_deref(),
        Some("sbx secret set didn't work: error: keychain is locked")
    );
    assert_eq!(rt.state.openai, Account::Missing);
}

#[test]
fn a_key_left_unsaved_goes_with_esc_or_closing_settings() {
    let mut rt = runtime((900.0, 600.0));
    open_settings_checked(&mut rt);
    click(&mut rt, "account-use-key");
    rt.paste("sk-half-typed");
    press(&mut rt, Key::Escape);
    assert!(
        rt.state.key_entry.is_none(),
        "Esc in the field cancels the key"
    );
    assert!(rt.state.settings_open(), "and leaves Settings open");

    click(&mut rt, "account-use-key");
    rt.paste("sk-half-typed");
    settle(&mut rt);
    click(&mut rt, "settings-close");
    assert!(!rt.state.settings_open());
    assert!(rt.state.key_entry.is_none(), "closing Settings forgets it");
    click(&mut rt, "settings-button");
    assert_eq!(
        rt.state.settings_page,
        Page::Accounts,
        "Settings opens on the page it was left on"
    );
    assert!(rt.find("account-key").is_none());

    click(&mut rt, "account-use-key");
    rt.paste("sk-half-typed");
    settle(&mut rt);
    click(&mut rt, "settings-nav-general");
    assert!(
        rt.find("account-status").is_none() && rt.find("settings-open-in-only").is_some(),
        "General shows"
    );
    assert!(
        rt.state.key_entry.is_none(),
        "leaving Accounts forgets it too"
    );
}

#[test]
fn sign_in_with_chatgpt_runs_sbxs_sign_in_in_terminal() {
    let mut rt = runtime((900.0, 600.0));
    let dir = scripts_dir(&mut rt, "sign-in");
    open_settings_checked(&mut rt);
    click(&mut rt, "account-sign-in");
    let script = dir.join("Sign_in_to_OpenAI.command");
    assert_eq!(opened_paths(&mut rt), std::slice::from_ref(&script));
    let written = std::fs::read_to_string(&script).unwrap();
    assert!(
        written.contains("\n/opt/homebrew/bin/sbx secret set openai --oauth\n"),
        "{written}"
    );
    assert!(
        written.contains("read _"),
        "stays open to show how it went: {written}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn coming_back_from_signing_in_checks_the_account_again() {
    static STORED: Mutex<Option<String>> = Mutex::new(None);
    fn openai(_: &Path) -> Result<Option<String>, String> {
        Ok(STORED.lock().unwrap().clone())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            openai,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_settings_checked(&mut rt);
    assert_eq!(rt.state.openai, Account::Missing);
    rt.window_focus(false);
    settle(&mut rt);
    *STORED.lock().unwrap() = Some("oauth".into());
    rt.window_focus(true);
    wait_until(&mut rt, |s| s.openai == Account::Stored("oauth".into()));
    assert_eq!(
        text_of(&rt, "account-status").as_deref(),
        Some("Signed in with ChatGPT")
    );
}
