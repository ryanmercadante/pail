//! The accounts every sandbox's agents use: checking them, saving an API key, removing one, and
//! ChatGPT sign-in.

use super::*;
use crate::ui::accounts::Account;

/// Asks sbx how each account is stored. What's showing stays until the answer. Without a
/// working sbx there's no asking, which Settings says.
pub(super) fn start_account_check(s: &mut State) {
    let path = match &s.cli {
        Cli::Ready { path, .. } => path.clone(),
        Cli::Checking => return,
        Cli::Missing | Cli::Failed { .. } => {
            s.account_checks.next();
            s.accounts = Accounts::NoCli;
            return;
        }
    };
    let (accounts, attempt) = (s.backend.accounts, s.account_checks.next());
    let started = in_background(
        s,
        "sbx secret ls",
        move || (attempt, accounts(&path)),
        |s, (attempt, answer), _| {
            if attempt == s.account_checks.current() {
                s.accounts = Accounts::from_answer(answer)
            }
        },
    );
    if let Err(message) = started {
        s.accounts = Accounts::Failed(message);
    }
}

/// Use API Key…: shows the key field for `service`, focused, in place of any other. Only for an
/// account sbx said is missing, since `sbx secret set --force` replaces one that's there.
pub(super) fn use_key(s: &mut State, service: Service, tx: &mut Tx) {
    if s.accounts.get(service) != Account::Missing {
        return;
    }
    s.key_entry = Some((service, TextEdit::default()));
    s.account_error = None;
    tx.focus("account-key", false);
}

pub(super) fn cancel_key(s: &mut State) {
    s.key_entry = None;
}

/// Save: hands the typed key to sbx and forgets it. The field wipes its text as it goes, and
/// Pail's copy is wiped once sbx has it.
pub(super) fn save_key(s: &mut State, _: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let Some((service, key)) = s.key_entry.as_ref() else {
        return;
    };
    let (service, key) = (
        *service,
        zeroize::Zeroizing::new(key.text.trim().to_owned()),
    );
    if key.is_empty() || s.account_busy.is_some() {
        return;
    }
    let (save, path) = (s.backend.save_key, path.clone());
    s.key_entry = None;
    account_change(s, service, "sbx secret set", move || {
        save(&path, service, &key)
    });
}

/// Remove: removes `service`'s account from sbx.
pub(super) fn remove_account(s: &mut State, service: Service, _: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    if s.account_busy.is_some() {
        return;
    }
    let (remove, path) = (s.backend.remove_account, path.clone());
    account_change(s, service, "sbx secret rm", move || remove(&path, service));
}

/// Runs a change to `service`'s account in the background, then checks the accounts again.
pub(super) fn account_change(
    s: &mut State,
    service: Service,
    name: &str,
    work: impl FnOnce() -> Result<(), String> + Send + 'static,
) {
    s.account_busy = Some(service);
    s.account_error = None;
    let started = in_background(
        s,
        name,
        move || (service, work()),
        |s, (service, answer), _| {
            s.account_busy = None;
            s.account_error = answer.err().map(|why| (service, why));
            start_account_check(s);
        },
    );
    if let Err(message) = started {
        s.account_busy = None;
        s.account_error = Some((service, message));
    }
}

/// Sign in with ChatGPT: runs sbx's sign-in in Terminal or Rex. Coming back to Pail checks again.
pub(super) fn sign_in(s: &mut State, tx: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let job = accounts::sign_in_job(path);
    launch(s, job, tx);
}
