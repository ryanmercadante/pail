//! The detail card's Blocked hosts: the hosts the sandbox's network policy refused it, newest
//! first, each with why, from `sbx policy log`, and where it stands now, from `sbx policy check`.
//! One no rule allows can be allowed, for the sandbox or every sandbox.

use jiff::Timestamp;
use rune::{El, col, icon, row, text};
use rune_kit::{Button, IconButton, IconButtonVariant, Kit, Loader};

use super::harbor;
use pail_core::policy::{self, Blocked, Standing};

/// What the section shows and does.
pub struct BlockedHosts<'a, S> {
    /// As sbx last said for this sandbox: `None` until it first answers.
    pub list: Option<&'a Result<Vec<Blocked>, String>>,
    /// Now, to say how long ago each was.
    pub now: Timestamp,
    /// The sandbox's name, for the command that shows the rest.
    pub name: &'a str,
    pub collapsed: bool,
    pub toggle: fn(&mut S),
    /// The host being allowed, while sbx adds its rule.
    pub allowing: Option<&'a str>,
    /// The host the last Allow failed for, and why.
    pub error: Option<(&'a str, &'a str)>,
    /// Allow…: asks which sandboxes, for the host as logged.
    pub ask: fn(&mut S, &str),
}

pub fn section<S: 'static>(b: BlockedHosts<S>, k: &Kit) -> El {
    let count = b.list.and_then(|v| v.as_ref().ok()).map(Vec::len);
    let has_hosts = count.is_some_and(|n| n > 0);
    // Keep the header and its toggle at the same Rune paths while the list fades.
    let section = col().key("detail-blocked").w_full().gap(4.0);
    let mut label = harbor::section(k, &harbor::SHIELD, "Blocked hosts", count);
    if has_hosts {
        let chevron = k.glyph.chevron_down;
        let angle = if b.collapsed {
            -std::f32::consts::FRAC_PI_2
        } else {
            0.0
        };
        label = label.child(rune::spacer()).child(
            IconButton::from_el_with(move |ink| icon(chevron, 16.0).color(ink).rotate(angle))
                .variant(IconButtonVariant::GhostMuted)
                .label("Toggle blocked hosts")
                .expanded(!b.collapsed)
                .on_press(b.toggle)
                .build(k)
                .key("toggle-hosts"),
        );
    }
    let section = section.child(label.key("blocked-header"));
    if has_hosts && b.collapsed {
        return section;
    }
    let mut body = col().key("blocked-body").w_full();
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
            text("No blocked hosts in the log.")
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
    section.child(body)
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
    let can_allow = matches!(host.standing, Standing::Refused | Standing::Unchecked)
        && policy::allowable(target);
    let action = if b.allowing == Some(target) {
        Some(
            row()
                .key("allowing")
                .px(12.0)
                .child(Loader::new().size(14.0).build(k)),
        )
    } else if can_allow {
        let ask = b.ask;
        let asked = host.target.clone();
        Some(
            Button::new("Allow…")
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
        .py(9.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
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
                        .font(k.ty.mono)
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
        .children(error)
}

fn faint(k: &Kit, s: String) -> El {
    text(s).font(k.ty.small).color(k.c.text_faint).wrap()
}
