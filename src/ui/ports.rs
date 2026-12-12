//! The detail card's Ports: the sandbox's published ports, each with Open and Unpublish, and a
//! field to publish another while it's running.

use rune::{El, Key, KeyEvent, Mods, TextEdit, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, IconButton, IconButtonVariant, Kit, Loader, TextInput, glyphs,
};

use crate::sandbox::{Port, Sandbox};

/// What the section shows and does.
pub struct Ports<'a, S> {
    /// As `sbx port ls` last said for this sandbox: `None` until it first answers.
    pub list: Option<&'a Result<Vec<Port>, String>>,
    /// The port being typed.
    pub entry: &'a TextEdit,
    /// A publish or unpublish is under way.
    pub busy: bool,
    /// The sandbox is stopping, so publishing, which starts it, waits until it has.
    pub stopping: bool,
    /// Why the last one failed.
    pub error: Option<String>,
    pub edit: fn(&mut S) -> &mut TextEdit,
    pub publish: fn(&mut S, &mut Tx),
    pub unpublish: fn(&mut S, &Port, &mut Tx),
}

/// What `sbx port publish` gets for what's typed: `3000` publishes sandbox port 3000 at
/// `localhost:3000`, rather than at the random Mac port sbx picks when given none, and `8080:3000`
/// picks the Mac port. `None` for anything else.
pub fn spec(typed: &str) -> Option<String> {
    let number = |s: &str| s.trim().parse::<u16>().ok().filter(|&p| p != 0);
    match typed.trim().split_once(':') {
        None => number(typed).map(|p| format!("{p}:{p}")),
        Some((mac, sandbox)) => Some(format!("{}:{}", number(mac)?, number(sandbox)?)),
    }
}

/// Said under the field when what's typed isn't a port.
pub const NOT_A_PORT: &str =
    "Type the sandbox's port, like 3000, or a Mac port and the sandbox's, like 8080:3000.";

pub fn section<S: 'static>(sandbox: &Sandbox, p: Ports<S>, k: &Kit) -> El {
    let label = text("Ports").font(k.ty.small).color(k.c.text_faint);
    let mut body = col().w_full().gap(6.0);
    body = match p.list {
        None => body.child(faint(k, "Checking…").key("detail-ports-checking")),
        Some(Err(message)) => body.child(
            text(format!("Couldn't list the ports: {message}"))
                .key("detail-ports-failed")
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .selectable(true)
                .wrap(),
        ),
        Some(Ok(list)) if list.is_empty() => body.child(
            text("None")
                .key("detail-ports-none")
                .font(k.ty.ui)
                .color(k.c.text_faint),
        ),
        Some(Ok(list)) => body.children(
            list.iter()
                .enumerate()
                .map(|(i, port)| port_row(i, port, list, p.busy, p.unpublish, k)),
        ),
    };
    let running = sandbox.status == "running" && !p.stopping;
    if running {
        body = body.child(publish_row(&p, k));
    } else if (sandbox.status == "stopped" || p.stopping) && !sandbox.workspace_missing {
        // Publishing would start a stopped sandbox, which then stops again soon after.
        body =
            body.child(faint(k, "Open the sandbox to publish a port.").key("detail-ports-stopped"));
    }
    let typed = p.entry.text.trim();
    let problem = if let Some(message) = p.error {
        Some(message)
    } else if running && !typed.is_empty() && spec(typed).is_none() {
        Some(NOT_A_PORT.into())
    } else {
        None
    };
    body = body.children(problem.map(|message| {
        text(message)
            .key("detail-ports-error")
            .font(k.ty.small)
            .color(k.c.danger.fg)
            .selectable(true)
            .wrap()
    }));
    col()
        .key("detail-ports")
        .w_full()
        .gap(4.0)
        .child(label)
        .child(body)
}

/// Why a stopped sandbox's port with no Mac port can't be unpublished: sbx would take its other
/// bindings of that sandbox port with it.
pub const UNPUBLISH_WHEN_RUNNING: &str = "Open the sandbox to unpublish this one. Until it has a Mac port, sbx would unpublish the others to the same sandbox port with it.";

/// One port: where it is on the Mac and in the sandbox, then Open and Unpublish.
fn port_row<S: 'static>(
    i: usize,
    port: &Port,
    all: &[Port],
    busy: bool,
    unpublish: fn(&mut S, &Port, &mut Tx),
    k: &Kit,
) -> El {
    let ink = if port.inactive {
        k.c.text_faint
    } else {
        k.c.text_base
    };
    let mut what = format!("→ port {} in the sandbox", port.sandbox_port);
    if !port.protocol.is_empty() && !port.protocol.starts_with("tcp") {
        what.push_str(&format!(", {}", port.protocol.to_uppercase()));
    }
    if port.inactive {
        what.push_str(" · inactive until it starts");
    }
    let open = port.url().map(|url| {
        Button::new("Open")
            .variant(ButtonVariant::Ghost)
            .help(format!("Opens {url} in your browser"))
            .on_press_tx(move |_: &mut S, tx: &mut Tx| {
                // Only http: links reach here, which open_url always takes.
                let _ = tx.open_url(&url);
            })
            .build(k)
            .key(format!("detail-port-open-{i}"))
    });
    let gone = port.clone();
    let alone = port.unpublishes_alone(all);
    let remove = IconButton::new(&glyphs::CLOSE)
        .variant(IconButtonVariant::Ghost)
        .label("Unpublish")
        .help(if alone {
            format!("Unpublish {}", port.address())
        } else {
            UNPUBLISH_WHEN_RUNNING.into()
        })
        .disabled(busy || !alone)
        .on_press_tx(move |s: &mut S, tx: &mut Tx| unpublish(s, &gone, tx))
        .build(k)
        .key(format!("detail-port-unpublish-{i}"));
    row()
        .key(format!("detail-port-{i}"))
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            row()
                .gap(6.0)
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .center_y()
                .child(
                    text(port.address())
                        .key("address")
                        .font(k.ty.ui)
                        .color(ink)
                        .selectable(true),
                )
                .child(
                    text(what)
                        .key("what")
                        .font(k.ty.small)
                        .color(k.c.text_faint)
                        .wrap()
                        .shrink()
                        .min_w(0.0),
                ),
        )
        .children(open)
        .child(remove)
}

/// The field a port is typed in, and Publish, or a spinner while sbx works.
fn publish_row<S: 'static>(p: &Ports<S>, k: &Kit) -> El {
    let ready = spec(&p.entry.text).is_some() && !p.busy;
    let (publish, edit) = (p.publish, p.edit);
    let action = if p.busy {
        row()
            .key("detail-ports-busy")
            .px(12.0)
            .child(Loader::new().size(14.0).build(k))
    } else {
        Button::new("Publish")
            .disabled(!ready)
            .help("Runs sbx port publish, so it answers on your Mac")
            .on_press_tx(publish)
            .build(k)
            .key("detail-port-publish")
    };
    row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            TextInput::new(p.entry)
                .label("Port to publish")
                .placeholder("Port, like 3000")
                .width(Some(180.0))
                .on_edit(edit)
                .on_submit(publish)
                // Esc clears the field rather than leaving it to the window.
                .on_key(move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                    let esc = ev.key == Key::Escape && ev.mods == Mods::default();
                    if esc {
                        *edit(s) = TextEdit::default()
                    }
                    esc
                })
                .build(k)
                .key("detail-port-input"),
        )
        .child(action)
}

fn faint(k: &Kit, s: &str) -> El {
    text(s.to_owned())
        .font(k.ty.small)
        .color(k.c.text_faint)
        .wrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_port_publishes_at_the_same_mac_port_unless_one_is_given() {
        assert_eq!(spec("3000").as_deref(), Some("3000:3000"));
        assert_eq!(spec(" 8080:3000 ").as_deref(), Some("8080:3000"));
        for wrong in [
            "", "abc", "0", "65536", "3000:", ":3000", "1:2:3", "3000/udp", "-1",
        ] {
            assert_eq!(spec(wrong), None, "{wrong:?}");
        }
    }
}
