//! Confirm network changes against the selected sandbox. The listing closes these
//! dialogs if the sandbox disappears or is replaced while the user is deciding.

use super::*;
use policy::Scope;
use rune::ScrollSpec;
use rune_kit::{Button, ButtonVariant, Dialog, TextInput};

pub(super) fn publish(s: &mut State, tx: &mut Tx) {
    s.modal = Modal::Publish;
    s.port_error = None;
    tx.focus("detail-port-input", false);
}

pub(super) fn unpublish(s: &mut State, port: &Port, _: &mut Tx) {
    s.modal = Modal::Unpublish(port.clone());
}

pub(super) fn cancel(s: &mut State) {
    match s.modal {
        Modal::Publish => {
            s.port_entry = TextEdit::default();
            s.port_error = None;
        }
        Modal::Unpublish(_) | Modal::Allow(..) => {}
        _ => return,
    }
    s.modal = Modal::None;
}

fn confirm(s: &mut State, tx: &mut Tx) {
    match &s.modal {
        Modal::Publish => publish_port(s, tx),
        Modal::Allow(target, scope) => {
            let (target, scope) = (target.clone(), *scope);
            cancel(s);
            allow_host(s, &target, scope, tx);
        }
        Modal::Unpublish(port) => {
            let port = port.clone();
            cancel(s);
            unpublish_port(s, &port, tx);
        }
        _ => {}
    }
}

pub(super) fn dialog(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some(sb) = selected(s) else { return };
    let caption = |copy: String| text(copy).font(k.ty.ui).color(k.c.text_muted).wrap();
    let value = |copy: String| {
        text(copy)
            .font(k.ty.mono)
            .color(k.c.text_base)
            .selectable(true)
            .wrap()
    };
    let mut body = col().w_full().padding(22.0).gap(14.0);
    if s.cloud.enabled {
        body = body.child(caption(format!("This Mac · {}", sb.name)));
    }
    let busy = s.port_busy.is_some();
    let (title, action, key, disabled) =
        match &s.modal {
            Modal::Publish => {
                let typed = s.port_entry.text.trim();
                let spec = ports::spec(typed);
                let error = s
                    .port_error
                    .as_ref()
                    .filter(|(name, _)| *name == sb.name)
                    .map(|(_, why)| why.as_str())
                    .or_else(|| (!typed.is_empty() && spec.is_none()).then_some(ports::NOT_A_PORT));
                body = body
                    .child(
                        text("Port or mapping")
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base),
                    )
                    .child(
                        TextInput::new(&s.port_entry)
                            .label("Port to publish")
                            .placeholder("3000 or 8080:3000")
                            .width(None)
                            .height(36.0)
                            .on_edit(port_entry)
                            .on_change(|s: &mut State, _| s.port_error = None)
                            .on_submit(publish_port)
                            .read_only(busy)
                            .invalid(error.is_some())
                            .build(k)
                            .key("detail-port-input"),
                    )
                    .child(caption(
                        "Use one number for both ports, or enter the Mac port first.".into(),
                    ))
                    .children(spec.as_deref().and_then(|pair| pair.split_once(':')).map(
                        |(mac, port)| value(format!("localhost:{mac} → {} · {port}", sb.name)),
                    ))
                    .children(error.map(|why| {
                        caption(why.into())
                            .color(k.c.danger.fg)
                            .key("detail-ports-error")
                            .selectable(true)
                    }));
                (
                    "Publish a port",
                    if busy { "Publishing…" } else { "Publish" },
                    "detail-port-publish",
                    busy || spec.is_none(),
                )
            }
            Modal::Unpublish(port) => {
                body = body
                .child(caption(format!(
                    "Remove this mapping from {}. The service inside the sandbox can keep running.",
                    sb.name
                )))
                .child(value(format!(
                    "{} → {} {}",
                    port.address(),
                    port.sandbox_port,
                    port.protocol
                )));
                ("Unpublish port?", "Unpublish", "confirm-unpublish", busy)
            }
            Modal::Allow(target, scope) => {
                let choice = |label: String, which: Scope, key: &str| {
                    let selected = *scope == which;
                    row()
                        .w_full()
                        .key(key)
                        .role("radio")
                        .label(label.clone())
                        .checked(selected)
                        .center_y()
                        .gap(9.0)
                        .padding(9.0)
                        .radius(8.0)
                        .hover(k.c.hover)
                        .on_press(move |s: &mut State| {
                            if let Modal::Allow(_, scope) = &mut s.modal {
                                *scope = which
                            }
                        })
                        .child(rune::el().size(15.0, 15.0).radius(7.5).border(
                            if selected { 5.0 } else { 1.0 },
                            if selected {
                                k.c.text_accent
                            } else {
                                k.c.text_faint
                            },
                        ))
                        .child(
                            text(label)
                                .font(k.ty.ui)
                                .color(k.c.text_base)
                                .shrink()
                                .wrap(),
                        )
                };
                body = body
                    .key("detail-blocked-scopes")
                    .child(value(target.clone()).key("lead"))
                    .child(caption(
                        "Choose which sandboxes can reach this host.".into(),
                    ))
                    .child(
                        col()
                            .w_full()
                            .role("radiogroup")
                            .child(choice(
                                format!("Only {}", sb.name),
                                Scope::Sandbox,
                                "detail-blocked-allow-sandbox",
                            ))
                            .child(choice(
                                if s.cloud.enabled {
                                    "Every sandbox on This Mac"
                                } else {
                                    "Every sandbox"
                                }
                                .into(),
                                Scope::Every,
                                "detail-blocked-allow-every",
                            )),
                    )
                    .children((*scope == Scope::Every).then(|| {
                        caption("This also applies to future sandboxes.".into())
                            .color(k.c.warning.fg)
                    }));
                (
                    "Allow network access?",
                    "Allow host",
                    "confirm-allow",
                    s.allow_busy.is_some(),
                )
            }
            _ => return,
        };
    let waiting = busy && matches!(s.modal, Modal::Publish);
    let footer = row()
        .w_full()
        .gap(10.0)
        .justify_end()
        .child(
            Button::new("Cancel")
                .disabled(waiting)
                .on_press(cancel)
                .build(k)
                .key("network-cancel"),
        )
        .child(
            Button::new(action)
                .variant(ButtonVariant::Submit)
                .disabled(disabled)
                .on_press_tx(confirm)
                .build(k)
                .key(key),
        );
    Dialog::new("network-dialog", title)
        .open(true)
        .width(510.0)
        .fit()
        .on_close(cancel)
        .close_disabled(waiting)
        .child(
            col()
                .w_full()
                .min_h(0.0)
                .shrink()
                .scroll(ScrollSpec::default())
                .child(body),
        )
        .footer(footer)
        .build(k, layer);
}
