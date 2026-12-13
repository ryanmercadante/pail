//! What the detail card shows until the `sbx` CLI answers: a ring while Pail looks for it, the
//! install steps when it's missing, and what went wrong when it fails, each with Retry.

use rune::{El, Tx, row};
use rune_kit::{Button, Kit, Link};

use crate::ui::notice;
use pail_core::cli::sbx::{self, Cli};

pub fn view<S: 'static>(cli: &Cli, k: &Kit, retry: impl Fn(&mut S, &mut Tx) + 'static) -> El {
    let retry = Button::new("Retry")
        .on_press_tx(retry)
        .build(k)
        .key("setup-retry");
    match cli {
        // The app shows the sandboxes instead of this view once the CLI is ready.
        Cli::Checking | Cli::Ready { .. } => {
            notice::loading(k, "setup", "Looking for Docker Sandboxes…")
        }
        Cli::Missing => notice::message(
            k,
            "setup",
            "Docker Sandboxes isn't installed",
            "Pail manages sandboxes through Docker's sbx command-line tool. Install it with Homebrew in Terminal, then choose Retry.",
            Some(sbx::INSTALL_COMMANDS),
            row().gap(16.0).center_y().child(retry).child(
                Link::new("Installation guide")
                    .href(sbx::INSTALL_DOCS)
                    .build(k)
                    .key("setup-docs"),
            ),
        ),
        Cli::Failed { message } => notice::message(
            k,
            "setup",
            "Docker Sandboxes didn't respond",
            "Pail found sbx, but asking it for its version failed:",
            Some(message),
            retry,
        ),
    }
}
