//! The OpenAI account every sandbox uses: checking it, saving an API key, removing it, and
//! ChatGPT sign-in.

use super::*;

/// Asks sbx how the OpenAI account is stored. What's showing stays until the answer. Without a
/// working sbx there's no asking, which Settings says.
pub(super) fn start_account_check(s: &mut State) {
    let path = match &s.cli {
        Cli::Ready { path, .. } => path.clone(),
        Cli::Checking => return,
        Cli::Missing | Cli::Failed { .. } => {
            s.account_checks.next();
            s.openai = Account::NoCli;
            return;
        }
    };
    let (openai, attempt) = (s.backend.openai, s.account_checks.next());
    let started = in_background(
        s,
        "sbx secret ls",
        move || (attempt, openai(&path)),
        |s, (attempt, answer), _| {
            if attempt == s.account_checks.current() {
                s.openai = Account::from_answer(answer)
            }
        },
    );
    if let Err(message) = started {
        s.openai = Account::Failed(message);
    }
}

/// Use API Key…: shows the key field, focused.
pub(super) fn use_key(s: &mut State, tx: &mut Tx) {
    s.key_entry = Some(TextEdit::default());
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
    let key = zeroize::Zeroizing::new(
        s.key_entry
            .as_ref()
            .map(|k| k.text.trim().to_owned())
            .unwrap_or_default(),
    );
    if key.is_empty() || s.account_busy {
        return;
    }
    let (save, path) = (s.backend.save_key, path.clone());
    s.key_entry = None;
    account_change(s, "sbx secret set", move || save(&path, &key));
}

/// Remove: removes the OpenAI account from sbx.
pub(super) fn remove_account(s: &mut State, _: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    if s.account_busy {
        return;
    }
    let (remove, path) = (s.backend.remove_account, path.clone());
    account_change(s, "sbx secret rm", move || remove(&path));
}

/// Runs a change to the account in the background, then checks it again.
pub(super) fn account_change(
    s: &mut State,
    name: &str,
    work: impl FnOnce() -> Result<(), String> + Send + 'static,
) {
    s.account_busy = true;
    s.account_error = None;
    let started = in_background(s, name, work, |s, answer, _| {
        s.account_busy = false;
        s.account_error = answer.err();
        start_account_check(s);
    });
    if let Err(message) = started {
        s.account_busy = false;
        s.account_error = Some(message);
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
