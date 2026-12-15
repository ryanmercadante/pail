//! The detail card's contents: the selected sandbox's name, status, workspaces, agent and ports,
//! and the buttons that open its agent, or a shell beside it, in Terminal or Rex, and stop it.

use pail_core::agent::Agent;
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit};

use crate::ui::{harbor, status};
use pail_core::sandbox::Sandbox;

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

/// `sections` go under the sandbox's fields: its Ports, from [`crate::ui::ports`], and Blocked
/// hosts, from [`crate::ui::blocked`].
pub fn view<S: 'static>(
    sandbox: Option<&Sandbox>,
    width: f32,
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
    let folders = s.folders();
    let workspace = folders.first().map_or("No workspace", String::as_str);
    let header = banner(
        s,
        width,
        k,
        workspace,
        if stop.stopping { "stopping" } else { &s.status },
    );
    let extra = folders.iter().skip(1).enumerate().map(|(i, folder)| {
        row()
            .key(format!("detail-extra-{i}"))
            .w_full()
            .center_y()
            .gap(8.0)
            .child(harbor::folder(folder, k))
            .child(
                text(folder.clone())
                    .key("value")
                    .font(k.ty.mono)
                    .color(k.c.text_muted)
                    .selectable(true)
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            )
    });
    let size = if width >= 520.0 {
        ControlSize::Large
    } else {
        ControlSize::Regular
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
        button
            .icon(&harbor::PROMPT)
            .control_size(size)
            .build(k)
            .key("detail-shell")
    });
    let action = if s.status == "stopped" {
        "Start"
    } else {
        "Open"
    };
    let button = if open.opening && !open.opening_shell {
        Button::new("Opening…").variant(ButtonVariant::Loading)
    } else if open.opening || stop.stopping {
        Button::new(format!("{action} in {}", open.app)).disabled(true)
    } else if s.workspace_missing {
        Button::new(format!("{action} in {}", open.app))
            .disabled(true)
            .help("sbx won't open it until its workspace folder is back")
    } else {
        Button::new(format!("{action} in {}", open.app))
            .help(format!(
                "Runs sbx run --name {} in {} (⌘O)",
                s.name, open.app
            ))
            .on_press_tx(open.press)
    };
    let mut primary = button.icon(&harbor::TERMINAL).control_size(size);
    if !open.opening || open.opening_shell {
        primary = primary.variant(ButtonVariant::Submit);
    }
    if width >= 540.0 {
        primary = primary.trailing(text("⌘O").font(k.ty.small).color(k.c.submit_fg.alpha(0.8)));
    }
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
                .icon(&harbor::STOP)
                .variant(ButtonVariant::GhostMuted)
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
                .icon(&harbor::TRASH)
                .variant(ButtonVariant::GhostMuted)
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
        .padding(if width >= 500.0 { 24.0 } else { 16.0 })
        .gap(16.0)
        .child(header)
        .children(s.workspace_missing.then(|| missing(k, &s.status)))
        .children(extra)
        .child(
            row()
                .key("detail-actions")
                .w_full()
                .gap(8.0)
                .center_y()
                .flex_wrap()
                .child(primary.build(k).key("detail-open"))
                .children(shell_button)
                .child(rune::spacer())
                .children(stop_button),
        )
        .children(
            open.error
                .map(|message| error(k, "detail-open-error", message)),
        )
        .children(
            stop.error
                .map(|message| error(k, "detail-stop-error", message)),
        )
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
        .child(text(format!("Move the folder back to its original path to open this sandbox. You can also {remove}. Your files stay on your Mac."))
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

pub fn banner(s: &Sandbox, width: f32, k: &Kit, workspace: &str, state: &str) -> El {
    let agent = Agent::from_id(&s.agent).map_or(s.agent.as_str(), |a| a.label());
    let agent = if agent.is_empty() {
        "Unknown agent"
    } else {
        agent
    };
    // Save space for the lighthouse when the name and up to two lines of path fit.
    let available = width - 92.0;
    let illustrated = width >= 540.0
        && (s.name.chars().count() as f32 * 15.0).max(workspace.chars().count() as f32 * 8.0 / 2.0)
            <= available - 205.0;
    let title = harbor::heading(k, if illustrated { 27.0 } else { 22.0 });
    harbor::banner(k, illustrated).child(
        col()
            .w_full()
            .gap(7.0)
            .px(20.0)
            .py(18.0)
            .pr(if illustrated { 192.0 } else { 20.0 })
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(10.0)
                    .child(status::badge(state, k))
                    .child(text("/").font(k.ty.small).color(k.c.text_faint))
                    .child(
                        row().key("detail-agent").min_w(0.0).shrink().child(
                            text(agent.to_owned())
                                .key("value")
                                .font(k.ty.small_medium)
                                .color(k.c.text_muted)
                                .wrap()
                                .shrink(),
                        ),
                    ),
            )
            .child(
                text(s.name.clone())
                    .key("detail-name")
                    .font(title)
                    .color(k.c.text_base)
                    .selectable(true)
                    .wrap(),
            )
            .child(
                col().key("detail-workspace").w_full().child(
                    text(workspace.to_owned())
                        .key("value")
                        .font(k.ty.mono)
                        .color(if s.workspace_missing {
                            k.c.warning.fg
                        } else {
                            k.c.text_muted
                        })
                        .selectable(true)
                        .wrap(),
                ),
            ),
    )
}
