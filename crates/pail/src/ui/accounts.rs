//! The accounts sandboxes' agents sign in with, as sbx stores them on the Mac (`sbx secret`), and
//! their page in Settings. sbx's proxy adds them to the agent's requests, so a key never enters a
//! sandbox, and Pail never keeps one: a typed key goes straight to sbx. There's OpenAI, which Codex
//! uses, and Anthropic, which Claude Code uses.

use rune::{El, Key, KeyEvent, Mods, TextEdit, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Loader, TextInput};

use crate::ui::settings;
use pail_core::agent::Service;
use pail_core::cli::sbx;
use pail_core::cli::session::Job;

/// Every service's account, as sbx last reported them. One `sbx secret ls` answers for all.
#[derive(Clone, Debug, PartialEq)]
pub enum Accounts {
    Checking,
    /// sbx is missing or doesn't work, so there's no asking it.
    NoCli,
    /// How each service with an account has it stored.
    Known(sbx::Accounts),
    Failed(String),
}

impl Accounts {
    pub fn from_answer(answer: Result<sbx::Accounts, String>) -> Accounts {
        match answer {
            Ok(known) => Accounts::Known(known),
            Err(message) => Accounts::Failed(message),
        }
    }

    /// `service`'s account.
    pub fn get(&self, service: Service) -> Account {
        match self {
            Accounts::Checking => Account::Checking,
            Accounts::NoCli => Account::NoCli,
            Accounts::Known(known) => match known.get(&service) {
                Some(kind) => Account::Stored(kind.clone()),
                None => Account::Missing,
            },
            Accounts::Failed(message) => Account::Failed(message.clone()),
        }
    }

    /// Whether every service Pail shows has an account, so there's nothing to come back to check.
    pub fn all_stored(&self) -> bool {
        Service::ALL
            .iter()
            .all(|&s| matches!(self.get(s), Account::Stored(_)))
    }
}

/// One service's account.
#[derive(Clone, Debug, PartialEq)]
pub enum Account {
    Checking,
    /// sbx is missing or doesn't work, so there's no asking it.
    NoCli,
    /// None stored.
    Missing,
    /// Stored, with sbx's name for its kind (`service` for an API key).
    Stored(String),
    Failed(String),
}

impl Account {
    /// Whether to say how OpenCode uses a ChatGPT sign-in: not with an API key, which it uses as is.
    fn mentions_opencode(&self) -> bool {
        !matches!(self, Account::Stored(kind) if kind == "service")
    }

    fn describe(&self, service: Service) -> String {
        match self {
            Account::Checking => "Checking…".into(),
            Account::NoCli => "Needs sbx, which Pail can't find or run.".into(),
            Account::Missing => match service {
                Service::OpenAi => "Not set up. Codex starts signed out.".into(),
                Service::Anthropic => {
                    "Not set up. Sign in with /login in Claude Code instead.".into()
                }
            },
            Account::Stored(kind) if kind == "service" => "API key saved".into(),
            Account::Stored(kind) if kind.to_ascii_lowercase().contains("oauth") => match service {
                Service::OpenAi => "Signed in with ChatGPT".into(),
                Service::Anthropic => "Signed in with Claude".into(),
            },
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
        window: None,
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

/// What the page shows and does.
pub struct Section<S> {
    pub accounts: Accounts,
    /// The API key being typed, and for which service, while it is.
    pub key: Option<(Service, TextEdit)>,
    /// The service whose account is being saved or removed.
    pub busy: Option<Service>,
    /// Why the last change, or the sign-in, failed, and for which service.
    pub error: Option<(Service, String)>,
    /// The app sign-in runs in: Terminal or Rex.
    pub app: &'static str,
    pub sign_in: fn(&mut S, &mut Tx),
    pub use_key: fn(&mut S, Service, &mut Tx),
    pub key_edit: fn(&mut S) -> &mut TextEdit,
    pub save_key: fn(&mut S, &mut Tx),
    pub cancel_key: fn(&mut S),
    pub remove: fn(&mut S, Service, &mut Tx),
    /// Asks sbx again, after a check that failed.
    pub check_again: fn(&mut S, &mut Tx),
}

/// The Accounts page of Settings: one card with a row for each service, then what sbx does with
/// them, which is the same for all.
pub fn section<S: 'static>(a: Section<S>, k: &Kit) -> El {
    let rows = Service::ALL
        .into_iter()
        .flat_map(|service| service_rows(&a, service, k))
        .collect();
    // The page spaces its children apart; the note belongs to the card, so they're one child.
    col().w_full().child(
        col()
            .w_full()
            .gap(10.0)
            .child(settings::section(k, "accounts", "Sign-ins", rows))
            .child(settings::description(k, ABOUT).key("accounts-about")),
    )
}

/// What sbx does with every account, said once under them.
pub const ABOUT: &str = "Agents sign in with these in every sandbox. sbx keeps them on your Mac and adds them to the agent's requests as they leave, so they never enter a sandbox. A change applies straight away, running sandboxes included.";

/// One service's rows: how its account is set up and what can be done about it, then the key
/// being typed for it and why a change failed, while there are.
fn service_rows<S: 'static>(a: &Section<S>, service: Service, k: &Kit) -> Vec<El> {
    let id = service.id();
    let account = a.accounts.get(service);
    let status_ink = if matches!(account, Account::Failed(_)) {
        k.c.danger.fg
    } else {
        k.c.text_muted
    };
    let name = row()
        .gap(8.0)
        .center_y()
        .child(settings::title(k, service.label()))
        .child(
            text(service.agent().label())
                .font(k.ty.small)
                .color(k.c.text_faint),
        );
    let mut copy = col().gap(2.0).child(name).child(
        settings::description(k, account.describe(service))
            .key(format!("account-{id}-status"))
            .color(status_ink)
            .selectable(true),
    );
    if service == Service::OpenAi && account.mentions_opencode() {
        copy = copy.child(
            text(OPENCODE_NOTE)
                .key("account-opencode")
                .font(k.ty.small)
                .color(k.c.text_faint)
                .wrap()
                .selectable(true)
                .mt(4.0),
        );
    }

    let typing = a.key.as_ref().filter(|(s, _)| *s == service);
    let (use_key, remove) = (a.use_key, a.remove);
    let actions = if a.busy == Some(service) {
        row().child(Loader::new().size(14.0).build(k))
    } else if typing.is_some() {
        row()
    } else {
        match account {
            Account::Stored(_) => row().child(
                Button::new("Remove")
                    .variant(ButtonVariant::Neutral)
                    .disabled(a.busy.is_some())
                    .on_press_tx(move |s: &mut S, tx: &mut Tx| remove(s, service, tx))
                    .build(k)
                    .key(format!("account-{id}-remove")),
            ),
            Account::Checking | Account::NoCli => row(),
            // sbx saves a key over whatever's there, so not before Pail knows nothing is.
            Account::Failed(_) => row().child(
                Button::new("Check Again")
                    .variant(ButtonVariant::Neutral)
                    .disabled(a.busy.is_some())
                    .on_press_tx(a.check_again)
                    .build(k)
                    .key(format!("account-{id}-check-again")),
            ),
            Account::Missing => {
                let key_button = Button::new("Use API Key…")
                    .disabled(a.busy.is_some())
                    .on_press_tx(move |s: &mut S, tx: &mut Tx| use_key(s, service, tx));
                match service {
                    // A ChatGPT sign-in comes first; a key is the other way.
                    Service::OpenAi => col()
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
                            key_button
                                .variant(ButtonVariant::Ghost)
                                .build(k)
                                .key(format!("account-{id}-use-key")),
                        ),
                    // sbx can't sign in to Anthropic on the Mac; Claude Code's /login does it.
                    Service::Anthropic => {
                        row().child(key_button.build(k).key(format!("account-{id}-use-key")))
                    }
                }
            }
        }
    };
    let mut rows = vec![settings::setting(
        &format!("account-{id}-row"),
        copy,
        actions,
    )];

    if let Some((_, key)) = typing {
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
                        .label(format!("{} API key", service.label()))
                        .placeholder(format!("{}…", service.key_prefix()))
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
    if let Some((_, message)) = a.error.as_ref().filter(|(s, _)| *s == service) {
        rows.push(
            row().key("account-error-row").w_full().py(12.0).child(
                text(message.clone())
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
    rows
}

/// sbx swaps its ChatGPT sign-in into OpenCode's requests, but OpenCode only sends them to ChatGPT
/// once it has a ChatGPT login of its own. Signing in again there can cancel sbx's.
pub const OPENCODE_NOTE: &str = "With a ChatGPT sign-in, OpenCode needs its own ChatGPT login as well, once in each sandbox: /connect, then OpenAI, then Codex device code. Signing in there again can sign out the one here.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_how_each_account_is_set_up() {
        let known = Accounts::from_answer(Ok(sbx::Accounts::from([
            (Service::OpenAi, "oauth".into()),
            (Service::Anthropic, "service".into()),
        ])));
        assert_eq!(
            known.get(Service::OpenAi).describe(Service::OpenAi),
            "Signed in with ChatGPT"
        );
        assert_eq!(
            known.get(Service::Anthropic).describe(Service::Anthropic),
            "API key saved"
        );
        assert!(known.all_stored());

        let none = Accounts::from_answer(Ok(sbx::Accounts::new()));
        assert!(!none.all_stored());
        assert_eq!(
            none.get(Service::OpenAi).describe(Service::OpenAi),
            "Not set up. Codex starts signed out."
        );
        assert_eq!(
            none.get(Service::Anthropic).describe(Service::Anthropic),
            "Not set up. Sign in with /login in Claude Code instead."
        );
        assert_eq!(
            Account::Stored("oauth".into()).describe(Service::Anthropic),
            "Signed in with Claude",
            "Claude Code's /login in a sandbox, which sbx keeps"
        );
        assert_eq!(
            Account::Stored("something-new".into()).describe(Service::OpenAi),
            "Set up (something-new)"
        );
        assert_eq!(
            Accounts::from_answer(Err("daemon down".into()))
                .get(Service::Anthropic)
                .describe(Service::Anthropic),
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
