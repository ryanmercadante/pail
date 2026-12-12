//! The OpenAI and Anthropic accounts in Settings ▸ Accounts.

use super::*;
use std::sync::atomic::AtomicBool;

#[test]
fn without_sbx_settings_says_the_accounts_need_it() {
    let mut rt = launch((900.0, 600.0), || Cli::Missing);
    wait_for(&mut rt, |cli| *cli == Cli::Missing);
    rt.update(open_settings);
    settle(&mut rt);
    click(&mut rt, "settings-nav-accounts");
    for id in ["openai", "anthropic"] {
        assert_eq!(
            text_of(&rt, &format!("account-{id}-status")).as_deref(),
            Some("Needs sbx, which Pail can't find or run.")
        );
    }
    assert!(rt.find("account-sign-in").is_none());
}

#[test]
fn settings_saves_an_anthropic_api_key_through_sbx_and_forgets_it() {
    static STORED: Mutex<Option<String>> = Mutex::new(None);
    static SAVED: Mutex<Vec<(Service, String)>> = Mutex::new(Vec::new());
    fn accounts(_: &Path) -> Result<sbx::Accounts, String> {
        Ok(STORED
            .lock()
            .unwrap()
            .clone()
            .map(|kind| (Service::Anthropic, kind))
            .into_iter()
            .collect())
    }
    fn save(_: &Path, service: Service, key: &str) -> Result<(), String> {
        SAVED.lock().unwrap().push((service, key.to_owned()));
        *STORED.lock().unwrap() = Some("service".into());
        Ok(())
    }
    fn remove(_: &Path, service: Service) -> Result<(), String> {
        assert_eq!(service, Service::Anthropic);
        *STORED.lock().unwrap() = None;
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            accounts,
            save_key: save,
            remove_account: remove,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_settings_checked(&mut rt);
    assert_eq!(
        text_of(&rt, "account-anthropic-status").as_deref(),
        Some("Not set up. Sign in with /login in Claude Code instead.")
    );
    assert!(
        rt.find("account-key").is_none(),
        "no key field until Use API Key…"
    );

    click(&mut rt, "account-anthropic-use-key");
    assert!(rt.find("account-anthropic-use-key").is_none());
    assert!(
        rt.find("account-sign-in").is_some(),
        "OpenAI's section is left as it was"
    );
    rt.paste("  sk-ant-test 123\n");
    settle(&mut rt);
    click(&mut rt, "account-key-save");
    assert!(
        rt.state.key_entry.is_none(),
        "the typed key is dropped as it goes to sbx"
    );
    wait_until(&mut rt, |s| {
        s.account_busy.is_none()
            && account(s, Service::Anthropic) == Account::Stored("service".into())
    });
    assert_eq!(
        *SAVED.lock().unwrap(),
        [(Service::Anthropic, "sk-ant-test 123".to_owned())],
        "trimmed, for Anthropic"
    );
    assert_eq!(
        text_of(&rt, "account-anthropic-status").as_deref(),
        Some("API key saved")
    );
    assert_eq!(
        text_of(&rt, "account-openai-status").as_deref(),
        Some("Not set up. Codex starts signed out.")
    );
    assert!(rt.find("account-key").is_none());

    click(&mut rt, "account-anthropic-remove");
    wait_until(&mut rt, |s| {
        s.account_busy.is_none() && account(s, Service::Anthropic) == Account::Missing
    });
    assert!(
        rt.find("account-anthropic-use-key").is_some(),
        "offers setup again"
    );
    assert!(rt.find("account-error").is_none());
}

#[test]
fn a_key_sbx_refuses_says_why_and_a_blank_one_isnt_sent() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn refuse(_: &Path, _: Service, _: &str) -> Result<(), String> {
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
    click(&mut rt, "account-openai-use-key");
    rt.paste("   ");
    settle(&mut rt);
    click(&mut rt, "account-key-save");
    press(&mut rt, Key::Enter);
    assert_eq!(CALLS.load(Ordering::SeqCst), 0, "nothing to save");
    assert!(rt.state.key_entry.is_some());

    rt.paste("sk-test");
    press(&mut rt, Key::Enter);
    wait_until(&mut rt, |s| {
        s.account_busy.is_none() && s.account_error.is_some()
    });
    assert_eq!(CALLS.load(Ordering::SeqCst), 1);
    assert_eq!(
        text_of(&rt, "account-error").as_deref(),
        Some("sbx secret set didn't work: error: keychain is locked")
    );
    assert_eq!(account(&rt.state, Service::OpenAi), Account::Missing);
}

#[test]
fn a_key_left_unsaved_goes_with_esc_or_closing_settings() {
    let mut rt = runtime((900.0, 600.0));
    open_settings_checked(&mut rt);
    click(&mut rt, "account-openai-use-key");
    rt.paste("sk-half-typed");
    press(&mut rt, Key::Escape);
    assert!(
        rt.state.key_entry.is_none(),
        "Esc in the field cancels the key"
    );
    assert!(rt.state.settings_open(), "and leaves Settings open");

    click(&mut rt, "account-openai-use-key");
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

    click(&mut rt, "account-openai-use-key");
    rt.paste("sk-half-typed");
    settle(&mut rt);
    click(&mut rt, "settings-nav-general");
    assert!(
        rt.find("account-openai-status").is_none() && rt.find("settings-open-in-only").is_some(),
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
    fn accounts(_: &Path) -> Result<sbx::Accounts, String> {
        Ok(STORED
            .lock()
            .unwrap()
            .clone()
            .map(|kind| (Service::OpenAi, kind))
            .into_iter()
            .collect())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            accounts,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_settings_checked(&mut rt);
    assert_eq!(account(&rt.state, Service::OpenAi), Account::Missing);
    rt.window_focus(false);
    settle(&mut rt);
    *STORED.lock().unwrap() = Some("oauth".into());
    rt.window_focus(true);
    wait_until(&mut rt, |s| {
        account(s, Service::OpenAi) == Account::Stored("oauth".into())
    });
    assert_eq!(
        text_of(&rt, "account-openai-status").as_deref(),
        Some("Signed in with ChatGPT")
    );
}

/// sbx saves a key over whatever account is there, so a check that failed offers no key, only
/// checking again: a sign-in Pail couldn't see stays.
#[test]
fn a_failed_check_offers_checking_again_not_a_key() {
    static DOWN: AtomicBool = AtomicBool::new(true);
    static SAVED: AtomicUsize = AtomicUsize::new(0);
    fn accounts(_: &Path) -> Result<sbx::Accounts, String> {
        if DOWN.load(Ordering::SeqCst) {
            return Err("daemon down".into());
        }
        Ok([(Service::Anthropic, "oauth".to_owned())]
            .into_iter()
            .collect())
    }
    fn save(_: &Path, _: Service, _: &str) -> Result<(), String> {
        SAVED.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            accounts,
            save_key: save,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_settings_checked(&mut rt);
    assert_eq!(
        text_of(&rt, "account-anthropic-status").as_deref(),
        Some("Couldn't check: daemon down")
    );
    for id in ["openai", "anthropic"] {
        assert!(rt.find(&format!("account-{id}-use-key")).is_none());
    }
    assert!(rt.find("account-sign-in").is_none());
    rt.update(|s, tx| use_key(s, Service::Anthropic, tx));
    settle(&mut rt);
    assert!(rt.state.key_entry.is_none(), "no field to type a key in");

    DOWN.store(false, Ordering::SeqCst);
    click(&mut rt, "account-anthropic-check-again");
    wait_until(&mut rt, |s| {
        account(s, Service::Anthropic) == Account::Stored("oauth".into())
    });
    assert_eq!(
        text_of(&rt, "account-anthropic-status").as_deref(),
        Some("Signed in with Claude")
    );
    assert_eq!(SAVED.load(Ordering::SeqCst), 0);
}
