//! The accounts sandboxes' agents sign in with, as sbx stores them on the Mac (`sbx secret`), and
//! their section in Settings. sbx's proxy adds them to the agent's requests, so a key never enters
//! a sandbox, and Pail never keeps one: a typed key goes straight to sbx. For now there's OpenAI,
//! which Codex uses.

use rune::{El, Key, KeyEvent, Mods, TextEdit, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Loader, TextInput};

use crate::cli::session::Job;
use crate::ui::settings;

/// The OpenAI account every sandbox uses, as sbx last reported it.
#[derive(Clone, Debug, PartialEq)]
pub enum Account {
    Checking,
    /// sbx is missing or doesn't work, so there's no asking it.
    NoCli,
    /// None stored: Codex starts signed out.
    Missing,
    /// Stored, with sbx's name for its kind (`service` for an API key).
    Stored(String),
    Failed(String),
}

impl Account {
    pub fn from_answer(answer: Result<Option<String>, String>) -> Account {
        match answer {
            Ok(Some(kind)) => Account::Stored(kind),
            Ok(None) => Account::Missing,
            Err(message) => Account::Failed(message),
        }
    }

    /// Whether to say how OpenCode uses a ChatGPT sign-in: not with an API key, which it uses as is.
    fn mentions_opencode(&self) -> bool {
        !matches!(self, Account::Stored(kind) if kind == "service")
    }

    fn describe(&self) -> String {
        match self {
            Account::Checking => "Checking…".into(),
            Account::NoCli => "Needs sbx, which Pail can't find or run.".into(),
            Account::Missing => "Not set up. Codex starts signed out.".into(),
            Account::Stored(kind) if kind == "service" => "API key saved".into(),
            Account::Stored(kind) if kind.to_ascii_lowercase().contains("oauth") => {
                "Signed in with ChatGPT".into()
            }
            Account::Stored(kind) => format!("Set up ({kind})"),
            Account::Failed(message) => format!("Couldn't check: {message}"),
        }
    }
}

/// The Terminal window or Rex session ChatGPT sign-in runs in.
pub const SIGN_IN_TITLE: &str = "Sign in to OpenAI";

/// ChatGPT sign-in: sbx's interactive OAuth flow, which opens the browser. It stays open after,
/// so what sbx said can be read.
pub fn sign_in_job(sbx: &std::path::Path) -> Job {
    Job {
        title: SIGN_IN_TITLE.into(),
        purpose: "sign in to OpenAI with ChatGPT for every sandbox".into(),
        cwd: None,
        argv: vec![
            sbx.to_string_lossy().into_owned(),
            "secret".into(),
            "set".into(),
            "openai".into(),
            "--oauth".into(),
        ],
        keep_open: true,
    }
}

/// What the section shows and does.
pub struct Section<S> {
    pub account: Account,
    /// The API key being typed, while it is.
    pub key: Option<TextEdit>,
    /// Saving or removing is under way.
    pub busy: bool,
    /// Why the last change, or the sign-in, failed.
    pub error: Option<String>,
    /// The app sign-in runs in: Terminal or Rex.
    pub app: &'static str,
    pub sign_in: fn(&mut S, &mut Tx),
    pub use_key: fn(&mut S, &mut Tx),
    pub key_edit: fn(&mut S) -> &mut TextEdit,
    pub save_key: fn(&mut S, &mut Tx),
    pub cancel_key: fn(&mut S),
    pub remove: fn(&mut S, &mut Tx),
}

/// The Accounts page of Settings.
pub fn section<S: 'static>(a: Section<S>, k: &Kit) -> El {
    let status_ink = if matches!(a.account, Account::Failed(_)) {
        k.c.danger.fg
    } else {
        k.c.text_base
    };
    let copy = col().gap(2.0)
        .child(settings::title(k, a.account.describe()).key("account-status").color(status_ink).selectable(true))
        .child(settings::description(k, "Every sandbox's agent signs in with this. sbx keeps it on your Mac and adds it to the agent's requests as they leave, so it never enters a sandbox. A change applies straight away, running sandboxes included."));

    let actions = if a.busy {
        row().child(Loader::new().size(14.0).build(k))
    } else if a.key.is_some() {
        row()
    } else {
        match a.account {
            Account::Stored(_) => row().child(
                Button::new("Remove")
                    .variant(ButtonVariant::Neutral)
                    .on_press_tx(a.remove)
                    .build(k)
                    .key("account-remove"),
            ),
            Account::Checking | Account::NoCli => row(),
            Account::Missing | Account::Failed(_) => col()
                .gap(6.0)
                .items_end()
                .child(
                    Button::new("Sign in with ChatGPT")
                        .help(format!("Runs sbx secret set openai --oauth in {}", a.app))
                        .on_press_tx(a.sign_in)
                        .build(k)
                        .key("account-sign-in"),
                )
                .child(
                    Button::new("Use API Key…")
                        .variant(ButtonVariant::Ghost)
                        .on_press_tx(a.use_key)
                        .build(k)
                        .key("account-use-key"),
                ),
        }
    };
    let mut rows = vec![settings::setting("account-row", copy, actions)];

    if let Some(key) = a.key.as_ref() {
        let cancel = a.cancel_key;
        let ready = !key.text.trim().is_empty();
        rows.push(
            row()
                .key("account-key-row")
                .w_full()
                .py(12.0)
                .gap(8.0)
                .center_y()
                .child(
                    TextInput::new(key)
                        .secure()
                        .label("OpenAI API key")
                        .placeholder("sk-…")
                        .width(None)
                        .on_edit(a.key_edit)
                        .on_submit(a.save_key)
                        // The field would otherwise keep Esc to itself.
                        .on_key(move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                            let esc = ev.key == Key::Escape && ev.mods == Mods::default();
                            if esc {
                                cancel(s)
                            }
                            esc
                        })
                        .build(k)
                        .key("account-key")
                        .grow(1.0),
                )
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Ghost)
                        .on_press(cancel)
                        .build(k)
                        .key("account-key-cancel"),
                )
                .child(
                    Button::new("Save")
                        .variant(ButtonVariant::Submit)
                        .disabled(!ready)
                        .on_press_tx(a.save_key)
                        .build(k)
                        .key("account-key-save"),
                ),
        );
    }
    if let Some(message) = a.error {
        rows.push(
            row().key("account-error-row").w_full().py(12.0).child(
                text(message)
                    .key("account-error")
                    .font(k.ty.small)
                    .color(k.c.danger.fg)
                    .selectable(true)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            ),
        );
    }

    col()
        .child(settings::section(k, "accounts", "OpenAI", rows))
        .children(a.account.mentions_opencode().then(|| {
            col()
                .key("account-opencode")
                .w_full()
                .gap(4.0)
                .child(
                    text("OpenCode")
                        .font(k.ty.small_medium)
                        .color(k.c.text_muted),
                )
                .child(settings::description(k, OPENCODE_NOTE).selectable(true))
        }))
}

/// sbx swaps its ChatGPT sign-in into OpenCode's requests, but OpenCode only sends them to ChatGPT
/// once it has a ChatGPT login of its own. Signing in again there can cancel sbx's.
pub const OPENCODE_NOTE: &str = "With a ChatGPT sign-in, OpenCode also needs its own ChatGPT login, once in each sandbox: /connect, then OpenAI, then Codex device code. Signing in there again can sign out the one here.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_the_account_is_set_up() {
        assert_eq!(Account::from_answer(Ok(None)), Account::Missing);
        assert_eq!(
            Account::from_answer(Ok(Some("service".into()))).describe(),
            "API key saved"
        );
        assert_eq!(
            Account::Stored("oauth".into()).describe(),
            "Signed in with ChatGPT"
        );
        assert_eq!(
            Account::Stored("something-new".into()).describe(),
            "Set up (something-new)"
        );
        assert_eq!(
            Account::from_answer(Err("daemon down".into())).describe(),
            "Couldn't check: daemon down"
        );
        assert!(
            Account::Stored("oauth".into()).mentions_opencode()
                && Account::Missing.mentions_opencode()
        );
        assert!(
            !Account::Stored("service".into()).mentions_opencode(),
            "OpenCode uses an API key as is"
        );
    }

    #[test]
    fn sign_in_runs_sbxs_oauth_flow_and_stays_open() {
        let job = sign_in_job(std::path::Path::new("/opt/homebrew/bin/sbx"));
        assert_eq!(
            job.argv,
            [
                "/opt/homebrew/bin/sbx",
                "secret",
                "set",
                "openai",
                "--oauth"
            ]
        );
        assert!(job.keep_open);
        assert_eq!(job.title, SIGN_IN_TITLE);
    }
}
