//! The detail card's Ports: the sandbox's published ports, each with Open and Unpublish, and
//! a button to publish another while it is running.

use rune::{El, Tx, col, icon, row, spacer, text};
use rune_kit::{Button, ButtonVariant, IconButton, IconButtonVariant, Kit, glyphs};

use super::harbor;
use pail_core::sandbox::{Port, Sandbox};

/// What the section shows and does.
pub struct Ports<'a, S> {
    /// As `sbx port ls` last said for this sandbox: `None` until it first answers.
    pub list: Option<&'a Result<Vec<Port>, String>>,
    /// A publish or unpublish is under way.
    pub busy: bool,
    /// The sandbox is stopping, so publishing, which starts it, waits until it has.
    pub stopping: bool,
    /// Why the last one failed.
    pub error: Option<String>,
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
    let mut label = harbor::section(
        k,
        &harbor::PORT,
        "Ports",
        p.list.and_then(|v| v.as_ref().ok()).map(Vec::len),
    );
    let mut body = col().w_full();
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
            text("No published ports.")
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
        label = label.child(spacer()).child(
            Button::new("Publish")
                .icon(&harbor::PLUS)
                .variant(ButtonVariant::Ghost)
                .disabled(p.busy)
                .on_press_tx(p.publish)
                .build(k)
                .key("add-port"),
        );
    } else if (sandbox.status == "stopped" || p.stopping) && !sandbox.workspace_missing {
        // Publishing would start a stopped sandbox, which then stops again soon after.
        body =
            body.child(faint(k, "Open the sandbox to publish a port.").key("detail-ports-stopped"));
    }
    body = body.children(p.error.map(|message| {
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
        .gap(9.0)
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
    let mut what = format!("→ {}", port.sandbox_port);
    if !port.protocol.is_empty() && !port.protocol.starts_with("tcp") {
        what.push_str(&format!(", {}", port.protocol.to_uppercase()));
    }
    if port.inactive {
        what.push_str(" · inactive until it starts");
    }
    let open = port.url().map(|url| {
        Button::new("Open")
            .trailing(icon(&harbor::EXTERNAL, 14.0).color(k.c.text_accent))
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
        .py(10.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            row()
                .gap(8.0)
                .flex_wrap()
                .grow(1.0)
                .shrink()
                .min_w(0.0)
                .center_y()
                .child(
                    text(port.address())
                        .key("address")
                        .font(k.ty.mono)
                        .wrap()
                        .shrink()
                        .min_w(0.0)
                        .color(ink)
                        .selectable(true),
                )
                .child(
                    text(what)
                        .key("what")
                        .font(k.ty.mono)
                        .color(k.c.text_faint)
                        .wrap()
                        .shrink()
                        .min_w(0.0),
                ),
        )
        .children(open)
        .child(remove)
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
