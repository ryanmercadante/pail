//! The detail card's Blocked hosts: the hosts the sandbox's network policy refused it, newest
//! first, each with why, from `sbx policy log`, and where it stands now, from `sbx policy check`.
//! One no rule allows can be allowed, for the sandbox or every sandbox.

use jiff::Timestamp;
use rune::{El, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Loader};

use crate::policy::{self, Blocked, Scope, Standing};

/// What the section shows and does.
pub struct BlockedHosts<'a, S> {
    /// As sbx last said for this sandbox: `None` until it first answers.
    pub list: Option<&'a Result<Vec<Blocked>, String>>,
    /// Now, to say how long ago each was.
    pub now: Timestamp,
    /// The sandbox's name, for the command that shows the rest.
    pub name: &'a str,
    /// The host, as logged, whose Allow is asking which sandboxes it's for.
    pub choosing: Option<&'a str>,
    /// The host being allowed, while sbx adds its rule.
    pub allowing: Option<&'a str>,
    /// The host the last Allow failed for, and why.
    pub error: Option<(&'a str, &'a str)>,
    /// Allow…: asks which sandboxes, for the host as logged.
    pub ask: fn(&mut S, &str),
    pub allow: fn(&mut S, &str, Scope, &mut Tx),
    pub cancel: fn(&mut S),
}

pub fn section<S: 'static>(b: BlockedHosts<S>, k: &Kit) -> El {
    let label = text("Blocked hosts").font(k.ty.small).color(k.c.text_faint);
    let mut body = col().w_full().gap(10.0);
    body = match b.list {
        None => body.child(faint(k, "Checking…".into()).key("detail-blocked-checking")),
        Some(Err(message)) => body.child(
            text(format!("Couldn't read the policy log: {message}"))
                .key("detail-blocked-failed")
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .selectable(true)
                .wrap(),
        ),
        Some(Ok(blocked)) if blocked.is_empty() => body.child(
            text("None")
                .key("detail-blocked-none")
                .font(k.ty.ui)
                .color(k.c.text_faint),
        ),
        Some(Ok(blocked)) => {
            let more = blocked.len().saturating_sub(policy::SHOWN);
            body.children(
                blocked
                    .iter()
                    .take(policy::SHOWN)
                    .enumerate()
                    .map(|(i, host)| host_row(i, host, &b, k)),
            )
            .children((more > 0).then(|| {
                faint(k, format!("And {more} more, in sbx policy log {}.", b.name))
                    .key("detail-blocked-more")
                    .selectable(true)
            }))
        }
    };
    col()
        .key("detail-blocked")
        .w_full()
        .gap(4.0)
        .child(label)
        .child(body)
}

/// One host: its name and Allow…, then why it was refused, how often and when last, or where it
/// stands now when that's changed.
fn host_row<S: 'static>(i: usize, host: &Blocked, b: &BlockedHosts<S>, k: &Kit) -> El {
    let times = match host.count {
        0 | 1 => "once".to_owned(),
        n => format!("{n} times"),
    };
    let reason = match &host.standing {
        Standing::DeniedByRule(id) => format!("Denied by rule {id}, which no allow rule overrides"),
        _ => host.why.clone(),
    };
    let mut said = format!("{reason} · {times}");
    if let Some(seen) = host.last_seen {
        said.push_str(&format!(" · {}", policy::ago(b.now, seen)));
    }
    let target = host.target.as_str();
    let choosing = b.choosing == Some(target);
    let can_allow = matches!(host.standing, Standing::Refused | Standing::Unchecked)
        && policy::allowable(target);
    let action = if b.allowing == Some(target) {
        Some(
            row()
                .key("allowing")
                .px(12.0)
                .child(Loader::new().size(14.0).build(k)),
        )
    } else if can_allow && !choosing {
        let ask = b.ask;
        let asked = host.target.clone();
        Some(
            Button::new("Allow…")
                .variant(ButtonVariant::Ghost)
                .disabled(b.allowing.is_some())
                .help(format!("Adds a rule allowing {target}"))
                .on_press(move |s: &mut S| ask(s, &asked))
                .build(k)
                .key(format!("detail-blocked-allow-{i}")),
        )
    } else {
        None
    };
    let allowed = (host.standing == Standing::Allowed).then(|| {
        text("Allowed now. It leaves this list once the sandbox reaches it.")
            .key("allowed")
            .font(k.ty.small)
            .color(k.c.success.fg)
            .wrap()
    });
    let error = b.error.filter(|(of, _)| *of == target).map(|(_, why)| {
        text(why.to_owned())
            .key("error")
            .font(k.ty.small)
            .color(k.c.danger.fg)
            .selectable(true)
            .wrap()
    });
    col()
        .key(format!("detail-blocked-{i}"))
        .w_full()
        .gap(2.0)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .center_y()
                .child(
                    text(host.host.clone())
                        .key("host")
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .selectable(true)
                        .wrap()
                        .grow(1.0)
                        .shrink()
                        .min_w(0.0),
                )
                .children(action),
        )
        .child(faint(k, said).key("why").selectable(true))
        .children(allowed)
        .children(choosing.then(|| scopes(host, b, k)))
        .children(error)
}

/// Which sandboxes to allow the host for, once Allow… is pressed.
fn scopes<S: 'static>(host: &Blocked, b: &BlockedHosts<S>, k: &Kit) -> El {
    let (allow, cancel) = (b.allow, b.cancel);
    let button = |label: &str, scope: Scope, help: String, key: &str| {
        let target = host.target.clone();
        Button::new(label)
            .help(help)
            .on_press_tx(move |s: &mut S, tx: &mut Tx| allow(s, &target, scope, tx))
            .build(k)
            .key(key)
    };
    row()
        .key("detail-blocked-scopes")
        .w_full()
        .gap(8.0)
        .pt(6.0)
        .center_y()
        .flex_wrap()
        .child(faint(k, format!("Allow {} for", host.target)).key("lead"))
        .child(button(
            "This Sandbox",
            Scope::Sandbox,
            format!(
                "Runs sbx policy allow network --sandbox {} {}",
                b.name, host.target
            ),
            "detail-blocked-allow-sandbox",
        ))
        .child(button(
            "Every Sandbox",
            Scope::Every,
            format!("Runs sbx policy allow network {}", host.target),
            "detail-blocked-allow-every",
        ))
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .on_press(cancel)
                .build(k)
                .key("detail-blocked-allow-cancel"),
        )
}

fn faint(k: &Kit, s: String) -> El {
    text(s).font(k.ty.small).color(k.c.text_faint).wrap()
}
