//! The detail card's contents: the selected sandbox's name, status, workspaces and agent, and
//! the buttons that open its agent in Terminal or Rex and stop it.

use rune::{El, TextStyle, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::sandbox::Sandbox;
use crate::ui::status;

/// Open in Terminal for the card's sandbox: whether it's just been pressed, why it last failed,
/// and what it does.
pub struct Open<S> {
    /// The app it opens in: Terminal or Rex.
    pub app: &'static str,
    pub opening: bool,
    pub error: Option<String>,
    pub press: fn(&mut S, &mut Tx),
}

/// Stop for the card's sandbox: whether it's stopping, why it last failed, and what it does.
pub struct Stop<S> {
    pub stopping: bool,
    pub error: Option<String>,
    pub press: fn(&mut S, &mut Tx),
    /// Remove…, for a stopped sandbox: asks to confirm.
    pub remove: fn(&mut S, &mut Tx),
}

pub fn view<S: 'static>(sandbox: Option<&Sandbox>, k: &Kit, open: Open<S>, stop: Stop<S>) -> El {
    let Some(s) = sandbox else {
        return row().w_full().h_full().center()
            .child(text("No sandbox selected").key("detail-empty").font(k.ty.ui).color(k.c.text_faint));
    };
    let title = TextStyle { size: 18.0, ..k.ty.ui_medium };
    let field = |key: &str, label: &str, value: &str, ink| {
        col().key(key).gap(2.0)
            .child(text(label.to_owned()).font(k.ty.small).color(k.c.text_faint))
            .child(text(value.to_owned()).key("value").font(k.ty.ui).color(ink).wrap())
    };
    let workspaces = match s.workspaces.as_slice() {
        [] => field("detail-workspace", "Workspace", "None", k.c.text_faint),
        [one] => field("detail-workspace", "Workspace", one, k.c.text_base),
        many => field("detail-workspace", "Workspaces", &many.join("\n"), k.c.text_base),
    };
    let button = if open.opening {
        Button::new("Opening…").variant(ButtonVariant::Loading)
    } else if stop.stopping {
        Button::new(format!("Open in {}", open.app)).disabled(true)
    } else {
        Button::new(format!("Open in {}", open.app)).help(format!("Runs sbx run --name {} in {} (⌘O)", s.name, open.app)).on_press_tx(open.press)
    };
    // Only a running sandbox has anything to stop, and only a stopped one can be removed.
    let stop_button = if stop.stopping {
        Some(Button::new("Stopping…").variant(ButtonVariant::Loading).build(k).key("detail-stop"))
    } else if s.status == "running" {
        Some(Button::new("Stop").help(format!("Runs sbx stop {}, which ends its open sessions. Open starts it again.", s.name)).on_press_tx(stop.press).build(k).key("detail-stop"))
    } else if s.status == "stopped" {
        Some(Button::new("Remove…").help(format!("Asks before running sbx rm {}. Its workspace files stay.", s.name)).on_press_tx(stop.remove).build(k).key("detail-remove"))
    } else {
        None
    };
    col().key("detail-sandbox").w_full().padding(24.0).gap(16.0)
        .child(row().w_full().gap(16.0)
            .child(col().gap(6.0).grow(1.0)
                .child(text(s.name.clone()).key("detail-name").font(title).color(k.c.text_base).wrap())
                .child(row().child(status::badge(if stop.stopping { "stopping" } else { &s.status }, k))))
            .child(row().gap(8.0)
                .children(stop_button)
                .child(button.build(k).key("detail-open"))))
        .children(open.error.map(|message| error(k, "detail-open-error", message)))
        .children(stop.error.map(|message| error(k, "detail-stop-error", message)))
        .child(workspaces)
        .child(field("detail-agent", "Agent", &s.agent, k.c.text_base))
}

fn error(k: &Kit, key: &str, message: String) -> El {
    text(message).key(key).font(k.ty.small).color(k.c.danger.fg).selectable(true).wrap()
}
