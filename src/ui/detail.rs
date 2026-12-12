//! The detail card's contents: the selected sandbox's name, status, workspaces, agent and ports,
//! and the buttons that open its agent, or a shell beside it, in Terminal or Rex, and stop it.

use crate::agent::Agent;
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
    /// What's opening is a shell, not the agent.
    pub opening_shell: bool,
    pub error: Option<String>,
    pub press: fn(&mut S, &mut Tx),
    /// Open Shell.
    pub shell: fn(&mut S, &mut Tx),
}

/// Stop for the card's sandbox: whether it's stopping, why it last failed, and what it does.
pub struct Stop<S> {
    pub stopping: bool,
    pub error: Option<String>,
    pub press: fn(&mut S, &mut Tx),
    /// Remove…, for a stopped sandbox: asks to confirm.
    pub remove: fn(&mut S, &mut Tx),
}

/// The narrowest the name gets beside the buttons before they go under it.
const TITLE_MIN: f32 = 220.0;

/// `sections` go under the sandbox's fields: its Ports, from [`crate::ui::ports`], and Blocked
/// hosts, from [`crate::ui::blocked`].
pub fn view<S: 'static>(
    sandbox: Option<&Sandbox>,
    k: &Kit,
    open: Open<S>,
    stop: Stop<S>,
    sections: Vec<El>,
) -> El {
    let Some(s) = sandbox else {
        return row().w_full().h_full().center().child(
            text("No sandbox selected")
                .key("detail-empty")
                .font(k.ty.ui)
                .color(k.c.text_faint),
        );
    };
    let title = TextStyle {
        size: 18.0,
        ..k.ty.ui_medium
    };
    let field = |key: &str, label: &str, value: &str, ink| {
        col()
            .key(key)
            .gap(2.0)
            .child(
                text(label.to_owned())
                    .font(k.ty.small)
                    .color(k.c.text_faint),
            )
            .child(
                text(value.to_owned())
                    .key("value")
                    .font(k.ty.ui)
                    .color(ink)
                    .wrap(),
            )
    };
    let ink = if s.workspace_missing {
        k.c.warning.fg
    } else {
        k.c.text_base
    };
    let workspaces = match s.folders().as_slice() {
        [] => field("detail-workspace", "Workspace", "None", k.c.text_faint),
        [one] => field("detail-workspace", "Workspace", one, ink),
        many => field("detail-workspace", "Workspaces", &many.join("\n"), ink),
    };
    // A shell sandbox's Open is already a shell.
    let shell_button = (s.agent != Agent::Shell.id()).then(|| {
        let button = if open.opening && open.opening_shell {
            Button::new("Opening…").variant(ButtonVariant::Loading)
        } else if open.opening || stop.stopping {
            Button::new("Open Shell").disabled(true)
        } else if s.workspace_missing {
            Button::new("Open Shell")
                .disabled(true)
                .help("sbx won't start it until its workspace folder is back")
        } else {
            Button::new("Open Shell")
                .help(format!(
                    "Runs a bash shell in it with sbx exec, in {}, beside the agent (⇧⌘O)",
                    open.app
                ))
                .on_press_tx(open.shell)
        };
        button.build(k).key("detail-shell")
    });
    let button = if open.opening && !open.opening_shell {
        Button::new("Opening…").variant(ButtonVariant::Loading)
    } else if open.opening || stop.stopping {
        Button::new(format!("Open in {}", open.app)).disabled(true)
    } else if s.workspace_missing {
        Button::new(format!("Open in {}", open.app))
            .disabled(true)
            .help("sbx won't open it until its workspace folder is back")
    } else {
        Button::new(format!("Open in {}", open.app))
            .help(format!(
                "Runs sbx run --name {} in {} (⌘O)",
                s.name, open.app
            ))
            .on_press_tx(open.press)
    };
    // Only a running sandbox has anything to stop, and only a stopped one can be removed.
    let stop_button = if stop.stopping {
        Some(
            Button::new("Stopping…")
                .variant(ButtonVariant::Loading)
                .build(k)
                .key("detail-stop"),
        )
    } else if s.status == "running" {
        Some(
            Button::new("Stop")
                .help(format!(
                    "Runs sbx stop {}, which ends its open sessions. Open starts it again.",
                    s.name
                ))
                .on_press_tx(stop.press)
                .build(k)
                .key("detail-stop"),
        )
    } else if s.status == "stopped" {
        Some(
            Button::new("Remove…")
                .help(format!(
                    "Asks before running sbx rm {}. Its workspace files stay.",
                    s.name
                ))
                .on_press_tx(stop.remove)
                .build(k)
                .key("detail-remove"),
        )
    } else {
        None
    };
    col()
        .key("detail-sandbox")
        .w_full()
        .padding(24.0)
        .gap(16.0)
        .child(
            // The buttons go under the name when the card's too narrow for both side by side.
            row()
                .w_full()
                .gap(16.0)
                .flex_wrap()
                .child(
                    col()
                        .gap(6.0)
                        .w(TITLE_MIN)
                        .grow(1.0)
                        .child(
                            text(s.name.clone())
                                .key("detail-name")
                                .font(title)
                                .color(k.c.text_base)
                                .wrap(),
                        )
                        .child(row().child(status::badge(
                            if stop.stopping { "stopping" } else { &s.status },
                            k,
                        ))),
                )
                .child(
                    row()
                        .gap(8.0)
                        .children(stop_button)
                        .children(shell_button)
                        .child(button.build(k).key("detail-open")),
                ),
        )
        .children(s.workspace_missing.then(|| missing(k, &s.status)))
        .children(
            open.error
                .map(|message| error(k, "detail-open-error", message)),
        )
        .children(
            stop.error
                .map(|message| error(k, "detail-stop-error", message)),
        )
        .child(workspaces)
        .child(field(
            "detail-agent",
            "Agent",
            // By name for the agents Pail offers, as sbx spells it for the rest.
            Agent::from_id(&s.agent).map_or(s.agent.as_str(), |a| a.label()),
            k.c.text_base,
        ))
        .children(sections)
}

/// The workspace folder is gone from where sbx mounted it, and what to do: put it back, or
/// remove the sandbox, which a running one has to stop for first.
fn missing(k: &Kit, status: &str) -> El {
    let remove = if status == "stopped" {
        "remove the sandbox"
    } else {
        "stop and remove the sandbox"
    };
    col().key("detail-workspace-missing").w_full().gap(4.0).padding(12.0).radius(6.0)
        .fill(k.c.warning.bg).border(1.0, k.c.warning.border)
        .child(text("Workspace folder is missing").key("title").font(k.ty.ui_medium).color(k.c.warning.fg))
        .child(text(format!("It was moved, renamed or deleted, and sbx won't open this sandbox until it's back. Move it back to the path below and Pail will notice, or {remove}: your files stay wherever they are now."))
            .font(k.ty.small).color(k.c.text_base).wrap())
}

fn error(k: &Kit, key: &str, message: String) -> El {
    text(message)
        .key(key)
        .font(k.ty.small)
        .color(k.c.danger.fg)
        .selectable(true)
        .wrap()
}
