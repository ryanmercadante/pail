//! A read-only source preview. Local sandbox controls live outside this page.

use super::{settings, status};
use pail_core::source::Snapshot;
use rune::{El, col, text};
use rune_kit::{Button, ButtonVariant, Kit, Switch};

pub fn page<S: 'static>(
    k: &Kit,
    enabled: bool,
    loading: bool,
    snapshot: &Snapshot,
    toggle: fn(&mut S),
    refresh: fn(&mut S),
) -> El {
    let copy = col().gap(5.0)
        .child(settings::title(k, "Show cloud sandboxes"))
        .child(settings::description(k,
            "List sandboxes from your Docker account when you open this page. This preview is read-only."));
    let switch = Switch::new(enabled)
        .label("Show cloud sandboxes")
        .hide_label()
        .on_toggle(toggle)
        .build(k)
        .key("cloud-toggle");
    let page = col().child(settings::setting("cloud-access", copy, switch));
    if !enabled {
        return page;
    }

    let failed = snapshot.error.is_some();
    let mut summary = col().gap(5.0).child(
        settings::title(
            k,
            if loading {
                "Checking Docker Cloud…"
            } else if failed {
                "Couldn’t refresh sandboxes"
            } else if snapshot.sandboxes.is_empty() {
                "No cloud sandboxes"
            } else {
                "Cloud sandboxes"
            },
        )
        .key("cloud-status"),
    );
    if let Some(error) = &snapshot.error {
        summary = summary.child(
            text(error.clone())
                .key("cloud-error")
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .wrap()
                .selectable(true),
        );
    }
    if let Some(time) = snapshot
        .last_success
        .and_then(|t| jiff::Timestamp::try_from(t).ok())
    {
        let stamp = match jiff::tz::TimeZone::try_system() {
            Ok(zone) => time
                .to_zoned_datetime(zone)
                .strftime("%b %-d, %H:%M:%S")
                .to_string(),
            Err(_) => time.strftime("%b %-d, %H:%M:%S UTC").to_string(),
        };
        let label = if failed {
            "Last known results"
        } else {
            "Updated"
        };
        summary = summary
            .child(settings::description(k, format!("{label} · {stamp}")).key("cloud-updated"));
    }
    let refresh = Button::new(if failed { "Retry" } else { "Refresh" })
        .variant(ButtonVariant::Neutral)
        .disabled(loading)
        .on_press(refresh)
        .build(k)
        .key("cloud-refresh");
    let mut list = col()
        .w_full()
        .child(settings::setting("cloud-summary", summary, refresh));
    for (i, sb) in snapshot.sandboxes.iter().enumerate() {
        let mut copy = col()
            .gap(4.0)
            .child(settings::title(k, &sb.name).key(format!("cloud-name-{i}")));
        let mut detail = Vec::new();
        if !sb.agent.is_empty() {
            detail.push(sb.agent.as_str());
        }
        if sb.name != sb.id {
            detail.push(sb.id.as_str());
        }
        if !detail.is_empty() {
            copy = copy.child(settings::description(k, detail.join(" · ")).selectable(true));
        }
        let state = if failed {
            settings::description(k, format!("Last seen {}", sb.status))
        } else {
            status::badge(&sb.status, k)
        };
        list = list.child(settings::setting(&format!("cloud-row-{i}"), copy, state));
    }
    page.child(list)
}
