//! A read-only source preview. Local sandbox controls live outside this page.

use super::{inventory::updated, settings, status};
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
    const LABEL: &str = "Show cloud sandboxes (Preview)";
    let copy = col().gap(5.0)
        .child(settings::title(k, LABEL))
        .child(settings::description(k,
            "Show your Docker Cloud sandboxes alongside This Mac in the sidebar. Cloud access is read-only."));
    let switch = Switch::new(enabled)
        .label(LABEL)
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
    if let Some(stamp) = updated(snapshot) {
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

/// Remote inventory metadata only. The cloud CLI doesn't supply local mounts or ports.
pub fn details<S: 'static>(
    k: &Kit,
    width: f32,
    sb: &pail_core::sandbox::Sandbox,
    snapshot: &Snapshot,
    loading: bool,
    refresh: fn(&mut S),
) -> El {
    use super::{detail, harbor};
    use pail_core::agent::Agent;
    let stale = snapshot.error.is_some();
    let agent = Agent::from_id(&sb.agent).map_or(sb.agent.as_str(), |a| a.label());
    let card = col()
        .key("cloud-details")
        .w_full()
        .padding(if width >= 500.0 { 24.0 } else { 16.0 })
        .gap(16.0)
        .child(detail::banner(
            sb,
            width,
            k,
            &sb.id,
            if stale { "stale" } else { &sb.status },
        ))
        .child(
            col()
                .w_full()
                .padding(14.0)
                .gap(5.0)
                .radius(10.0)
                .fill(if stale { k.c.warning.bg } else { k.c.layer_01 })
                .child(settings::title(
                    k,
                    if stale {
                        "Docker Cloud is unavailable"
                    } else {
                        "Read-only preview"
                    },
                ))
                .child(settings::description(
                    k,
                    if stale {
                        let stamp = updated(snapshot).unwrap_or_default();
                        format!(
                            "Last updated {stamp}. These sandboxes are excluded from live counts."
                        )
                    } else {
                        "Use the Docker CLI to manage this sandbox.".into()
                    },
                )),
        )
        .child(
            harbor::section(
                k,
                &harbor::CLOUD,
                if stale {
                    "Last known details"
                } else {
                    "Cloud details"
                },
                None,
            )
            .child(rune::spacer())
            .child(
                Button::new(if stale { "Retry" } else { "Refresh" })
                    .variant(ButtonVariant::GhostMuted)
                    .icon(&harbor::REFRESH)
                    .disabled(loading)
                    .on_press(refresh)
                    .build(k)
                    .key("cloud-reload"),
            ),
        );
    let created = sb
        .created_at
        .parse::<jiff::Timestamp>()
        .map(|time| super::inventory::local_time(time, "%b %-d, %Y"))
        .unwrap_or_else(|_| sb.created_at.clone());
    card.child(super::inventory::fields(
        k,
        &[
            ("Source", "Docker Cloud"),
            ("Agent", agent),
            (
                if stale { "Last status" } else { "Status" },
                sb.status.as_str(),
            ),
            ("Created", created.as_str()),
            ("Sandbox ID", sb.id.as_str()),
        ],
    ))
}
