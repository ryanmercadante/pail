//! The sandboxes `sbx ls` last reported, and what the detail card shows while there are none to
//! pick from: loading, an empty inventory, or a failed listing with the next step to take.

use std::path::Path;

use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::ui::notice;
use pail_core::cli::session::Job;
use pail_core::sandbox::Sandbox;

pub fn local_time(time: jiff::Timestamp, format: &str) -> String {
    match jiff::tz::TimeZone::try_system() {
        Ok(zone) => time.to_zoned_datetime(zone).strftime(format).to_string(),
        Err(_) => format!("{} UTC", time.strftime(format)),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Mac,
    Remote,
    Cloud,
}

impl Source {
    pub fn label(self) -> &'static str {
        match self {
            Self::Mac => "This Mac",
            Self::Remote => "Remote Host",
            Self::Cloud => "Docker Cloud",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Inventory {
    /// `sbx ls` hasn't answered yet, or the CLI isn't ready to ask.
    Loading,
    /// What `sbx ls` listed, possibly nothing.
    Loaded(Vec<Sandbox>),
    /// `sbx ls` failed; what it said.
    Failed(String),
}

impl Inventory {
    /// The listed sandboxes, or none while loading or failed.
    pub fn sandboxes(&self) -> &[Sandbox] {
        match self {
            Inventory::Loaded(list) => list,
            _ => &[],
        }
    }
}

/// Why `sbx ls` failed, as far as what it said tells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Trouble {
    /// `error: not signed in to Docker` / `try: sbx login`, as v0.55.0 says it.
    SignedOut,
    /// `sbx ls` starts a stopped daemon itself, silently, so this is one that didn't start: sbx
    /// says `start daemon: …`, `daemon failed to start properly within …`, `daemon exited
    /// unexpectedly` and the like.
    Daemon,
    Other,
}

pub fn trouble(message: &str) -> Trouble {
    let message = message.to_ascii_lowercase();
    if message.contains("not signed in") {
        Trouble::SignedOut
    } else if message.contains("daemon") {
        Trouble::Daemon
    } else {
        Trouble::Other
    }
}

pub const SIGN_IN_TITLE: &str = "Sign in to Docker";
pub const DIAGNOSE_TITLE: &str = "Diagnose Docker Sandboxes";

/// `sbx login`: Docker's sign-in, which opens the browser. It stays open after, so what sbx said
/// can be read.
pub fn sign_in_job(sbx: &Path) -> Job {
    Job {
        title: SIGN_IN_TITLE.into(),
        window: None,
        purpose: "sign in to Docker for Docker Sandboxes".into(),
        cwd: None,
        argv: vec![sbx.to_string_lossy().into_owned(), "login".into()],
        keep_open: true,
    }
}

/// `sbx diagnose`: sbx's own report on what's wrong with the install, the daemon included.
pub fn diagnose_job(sbx: &Path) -> Job {
    Job {
        title: DIAGNOSE_TITLE.into(),
        window: None,
        purpose: "diagnose the Docker Sandboxes install".into(),
        cwd: None,
        argv: vec![sbx.to_string_lossy().into_owned(), "diagnose".into()],
        keep_open: true,
    }
}

/// What the card does: list again, and run sign-in or diagnostics in the terminal app.
pub struct Actions<S> {
    pub new_sandbox: fn(&mut S, &mut Tx),
    pub reload: fn(&mut S, &mut Tx),
    pub sign_in: fn(&mut S, &mut Tx),
    pub diagnose: fn(&mut S, &mut Tx),
    /// The terminal app they run in: Terminal or Rex.
    pub app: &'static str,
    /// Just pressed, so the buttons wait.
    pub opening: bool,
    /// Why sign-in or diagnostics didn't open.
    pub error: Option<String>,
}

/// The card for an inventory with nothing to select.
pub fn view<S: 'static>(inventory: &Inventory, k: &Kit, actions: Actions<S>) -> El {
    let retry = |label: &str| {
        Button::new(label)
            .on_press_tx(actions.reload)
            .build(k)
            .key("inventory-reload")
    };
    let launches = |button: Button, key: &str| {
        let button = if actions.opening {
            button.disabled(true)
        } else {
            button
        };
        col()
            .gap(10.0)
            .child(
                row()
                    .gap(8.0)
                    .center_y()
                    .child(button.build(k).key(key))
                    .child(retry("Retry")),
            )
            .children(actions.error.clone().map(|message| {
                text(message)
                    .key("inventory-open-error")
                    .font(k.ty.small)
                    .color(k.c.danger.fg)
                    .selectable(true)
                    .wrap()
            }))
    };
    match inventory {
        Inventory::Loading => notice::loading(k, "inventory", "Loading sandboxes…"),
        Inventory::Loaded(_) => notice::message(
            k,
            "inventory",
            "No sandboxes yet",
            "Choose a workspace and an agent to create your first sandbox. Sandboxes created with sbx appear here too.",
            None,
            row()
                .w_full()
                .flex_wrap()
                .gap(8.0)
                .child(
                    Button::new("New Sandbox")
                        .icon(&super::harbor::PLUS)
                        .variant(ButtonVariant::Submit)
                        .on_press_tx(actions.new_sandbox)
                        .build(k)
                        .key("inventory-create"),
                )
                .child(retry("Check again")),
        ),
        Inventory::Failed(message) => match trouble(message) {
            Trouble::SignedOut => notice::message(
                k,
                "inventory",
                SIGN_IN_TITLE,
                &format!(
                    "Docker Sandboxes needs a Docker account. Sign in from {}, then come back: Pail checks again when its window comes to the front.",
                    actions.app
                ),
                None,
                launches(
                    Button::new("Sign In…")
                        .help(format!("Runs sbx login in {}", actions.app))
                        .on_press_tx(actions.sign_in),
                    "inventory-sign-in",
                ),
            ),
            Trouble::Daemon => notice::message(
                k,
                "inventory",
                "Docker Sandboxes didn't start",
                "sbx starts its background service when Pail asks for your sandboxes, and this time it didn't start. Retry, or run sbx's diagnostics to see why:",
                Some(message),
                launches(
                    Button::new("Run Diagnostics…")
                        .help(format!("Runs sbx diagnose in {}", actions.app))
                        .on_press_tx(actions.diagnose),
                    "inventory-diagnose",
                ),
            ),
            Trouble::Other => notice::message(
                k,
                "inventory",
                "Couldn't list sandboxes",
                "Asking sbx for your sandboxes failed:",
                Some(message),
                retry("Retry"),
            ),
        },
    }
}

pub fn updated(snapshot: &pail_core::source::Snapshot) -> Option<String> {
    let time = jiff::Timestamp::try_from(snapshot.last_success?).ok()?;
    Some(super::inventory::local_time(time, "%b %-d, %H:%M:%S"))
}

pub fn fields(k: &Kit, values: &[(&str, &str)]) -> El {
    let mut fields = col().w_full();
    for &(label, value) in values {
        if value.is_empty() {
            continue;
        }
        let state = label == "Status";
        fields = fields.child(
            rune::row()
                .w_full()
                .py(13.0)
                .center_y()
                .gap(8.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
                .child(text(label).w(96.0).font(k.ty.ui).color(k.c.text_muted))
                .child(if state {
                    super::status::badge(value, k)
                } else {
                    text(value.to_owned())
                        .font(if label == "Sandbox ID" {
                            k.ty.mono
                        } else {
                            k.ty.ui
                        })
                        .color(k.c.text_base)
                        .selectable(true)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0)
                }),
        );
    }
    fields
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_why_a_listing_failed() {
        // As v0.55.0 says it, signed out.
        assert_eq!(
            trouble("error: not signed in to Docker\n  try: sbx login"),
            Trouble::SignedOut
        );
        for daemon in [
            "error: start daemon: the startup deadline passed before the daemon could be started",
            "error: daemon failed to start properly within 30s",
            "error: daemon exited unexpectedly: exit status 1",
        ] {
            assert_eq!(trouble(daemon), Trouble::Daemon, "{daemon}");
        }
        assert_eq!(
            trouble("sbx ls didn't finish within 15 seconds."),
            Trouble::Other
        );
    }

    #[test]
    fn signs_in_and_diagnoses_in_a_window_that_stays_open() {
        let sbx = Path::new("/opt/homebrew/bin/sbx");
        let (sign_in, diagnose) = (sign_in_job(sbx), diagnose_job(sbx));
        assert_eq!(sign_in.argv, ["/opt/homebrew/bin/sbx", "login"]);
        assert_eq!(diagnose.argv, ["/opt/homebrew/bin/sbx", "diagnose"]);
        assert!(sign_in.keep_open && diagnose.keep_open);
    }
}
