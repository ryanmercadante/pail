//! The detail card's Blocked hosts: the hosts the sandbox's network policy refused it, newest
//! first, each with why, from `sbx policy log`. Read-only.

use jiff::Timestamp;
use rune::{El, col, text};
use rune_kit::Kit;

use crate::policy::{self, Blocked, Log};

/// What the section shows.
pub struct BlockedHosts<'a> {
    /// As `sbx policy log` last said for this sandbox: `None` until it first answers.
    pub log: Option<&'a Result<Log, String>>,
    /// When the sandbox was made: anything logged before is another sandbox's, with its name.
    pub since: Option<Timestamp>,
    /// Now, to say how long ago each was.
    pub now: Timestamp,
    /// The sandbox's name, for the command that shows the rest.
    pub name: &'a str,
}

/// How many show, newest first. The rest are counted.
const SHOWN: usize = 8;

pub fn section(b: BlockedHosts, k: &Kit) -> El {
    let label = text("Blocked hosts").font(k.ty.small).color(k.c.text_faint);
    let mut body = col().w_full().gap(8.0);
    body = match b.log {
        None => body.child(faint(k, "Checking…".into()).key("detail-blocked-checking")),
        Some(Err(message)) => body.child(
            text(format!("Couldn't read the policy log: {message}"))
                .key("detail-blocked-failed")
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .selectable(true)
                .wrap(),
        ),
        Some(Ok(log)) => {
            let blocked = log.blocked(b.since);
            if blocked.is_empty() {
                body.child(
                    text("None")
                        .key("detail-blocked-none")
                        .font(k.ty.ui)
                        .color(k.c.text_faint),
                )
            } else {
                let more = blocked.len().saturating_sub(SHOWN);
                body.children(
                    blocked
                        .iter()
                        .take(SHOWN)
                        .enumerate()
                        .map(|(i, host)| host_row(i, host, b.now, k)),
                )
                .children((more > 0).then(|| {
                    faint(k, format!("And {more} more, in sbx policy log {}.", b.name))
                        .key("detail-blocked-more")
                        .selectable(true)
                }))
            }
        }
    };
    col()
        .key("detail-blocked")
        .w_full()
        .gap(4.0)
        .child(label)
        .child(body)
}

/// One host: its name, then why it was refused, how often, and when it last was.
fn host_row(i: usize, host: &Blocked, now: Timestamp, k: &Kit) -> El {
    let times = match host.count {
        0 | 1 => "once".to_owned(),
        n => format!("{n} times"),
    };
    let mut said = format!("{} · {times}", host.why);
    if let Some(seen) = host.last_seen {
        said.push_str(&format!(" · {}", policy::ago(now, seen)));
    }
    col()
        .key(format!("detail-blocked-{i}"))
        .w_full()
        .gap(2.0)
        .child(
            text(host.host.clone())
                .key("host")
                .font(k.ty.ui)
                .color(k.c.text_base)
                .selectable(true)
                .wrap(),
        )
        .child(faint(k, said).key("why").selectable(true))
}

fn faint(k: &Kit, s: String) -> El {
    text(s).font(k.ty.small).color(k.c.text_faint).wrap()
}
