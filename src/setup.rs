//! What the detail card shows until the `sbx` CLI answers: a ring while Pail looks for it, the
//! install steps when it's missing, and what went wrong when it fails, each with Retry.

use rune::{El, ScrollSpec, TextStyle, Tx, col, row, text};
use rune_kit::{Button, Kit, Link, Loader};

use crate::sbx::{self, Cli};

/// The tallest the install commands or an error get before scrolling.
const CODE_MAX_H: f32 = 160.0;

pub fn view<S: 'static>(cli: &Cli, k: &Kit, retry: impl Fn(&mut S, &mut Tx) + 'static) -> El {
    let title = |t: &str| text(t.to_owned()).key("setup-title").font(TextStyle { size: 15.0, ..k.ty.ui_medium }).color(k.c.text_base).wrap();
    let body = |t: &str| text(t.to_owned()).font(k.ty.ui).color(k.c.text_muted).wrap();
    // Selectable, so the commands and the error can be copied. A long error scrolls inside its
    // box rather than pushing Retry out of the card.
    let code = |t: &str, key: &str| {
        col().w_full().max_h(CODE_MAX_H).radius(6.0).fill(k.c.bg_deep).border(1.0, k.c.border_muted)
            .scroll(ScrollSpec::default())
            .child(col().w_full().padding(10.0)
                .child(text(t.to_owned()).key(key).font(k.ty.mono).color(k.c.text_base).selectable(true).wrap()))
    };
    let retry = || Button::new("Retry").on_press_tx(retry).build(k).key("setup-retry");
    let content = match cli {
        // main.rs shows the sandboxes instead of this view once the CLI is ready.
        Cli::Checking | Cli::Ready { .. } => row().w_full().gap(8.0).center()
            .child(Loader::new().size(14.0).build(k))
            .child(text("Looking for Docker Sandboxes…").key("setup-title").font(k.ty.ui).color(k.c.text_muted)),
        Cli::Missing => col().w_full().gap(12.0)
            .child(title("Docker Sandboxes isn't installed"))
            .child(body("Pail manages sandboxes through Docker's sbx command-line tool. Install it with Homebrew in Terminal, then choose Retry."))
            .child(code(sbx::INSTALL_COMMANDS, "setup-install"))
            .child(row().gap(16.0).center_y()
                .child(retry())
                .child(Link::new("Installation guide").href(sbx::INSTALL_DOCS).build(k).key("setup-docs"))),
        Cli::Failed { message } => col().w_full().gap(12.0)
            .child(title("Docker Sandboxes didn't respond"))
            .child(body("Pail found sbx, but asking it for its version failed:"))
            .child(code(message, "setup-error"))
            .child(row().child(retry())),
    };
    row().key("setup").w_full().h_full().center().padding(24.0)
        .child(col().w_full().max_w(420.0).child(content))
}
