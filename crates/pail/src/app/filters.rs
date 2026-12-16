//! Source and status menus share the sidebar's search and keyboard selection.
use super::*;
use rune::{icon, spacer};
use rune_kit::{Button, ButtonVariant, Menu, MenuItem};

pub(super) fn controls(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let source_label = s
        .filters
        .source
        .map_or("All Sandboxes", |src| s.source_label(src));
    let trigger = Button::new(source_label.to_owned())
        .variant(ButtonVariant::Ghost)
        .trailing(icon(&harbor::DOWN, 14.0).color(k.c.text_muted))
        .help("Filter by source")
        .on_press(|s: &mut State| s.filters.menu = Some(FilterMenu::Source))
        .build(k);
    let mut sources = Menu::new("source-filter")
        .trigger(trigger)
        .open(s.filters.menu == Some(FilterMenu::Source))
        .min_width(192.0)
        .on_close(|s: &mut State| s.filters.menu = None);
    for source in std::iter::once(None).chain(s.sources().map(Some)) {
        let key = match source {
            None => "all",
            Some(Source::Mac) => "mac",
            Some(Source::Remote) => "remote",
            Some(Source::Cloud) => "cloud",
        };
        let mut item = MenuItem::new(
            source
                .map_or("All Sandboxes", |src| s.source_label(src))
                .to_owned(),
        )
        .key(format!("source-{key}"))
        .checked(s.filters.source == source)
        .on_select_tx(move |s: &mut State, tx| {
            s.filters.menu = None;
            s.filters.source = source;
            filter_changed(s, tx);
        });
        let count = match source {
            Some(src) => s.live_count(src),
            None => Some(s.sources().filter_map(|src| s.live_count(src)).sum()),
        };
        item = item.shortcut(count.map_or_else(|| "—".into(), |n| n.to_string()));
        if let Some(src) = source {
            item = item.icon(glyph(src));
        }
        sources = sources.item(item);
    }
    let mut trigger = row()
        .h(26.0)
        .center_y()
        .px(6.0)
        .gap(4.0)
        .radius(6.0)
        .focusable(true)
        .label("Filter by status")
        .help(s.filters.status.unwrap_or("Filter by status"))
        .on_press(|s: &mut State| s.filters.menu = Some(FilterMenu::Status));
    if let Some(status) = s.filters.status {
        trigger = trigger.fill(k.c.pressed);
        if s.sidebar.width() >= 240.0 {
            trigger = trigger.child(text(status).font(k.ty.small).color(k.c.text_accent));
        }
    }
    let trigger = trigger.child(
        icon(&harbor::FILTER, 16.0).color(if s.filters.status.is_some() {
            k.c.text_accent
        } else {
            k.c.text_muted
        }),
    );
    let mut statuses = Menu::new("status-filter")
        .placement(rune_kit::Placement::BottomEnd)
        .trigger(k.interactive(trigger))
        .open(s.filters.menu == Some(FilterMenu::Status))
        .on_close(|s: &mut State| s.filters.menu = None);
    for status in [None, Some("Running"), Some("Stopped")] {
        statuses = statuses.item(
            MenuItem::new(status.unwrap_or("Any status"))
                .key(format!("status-{}", status.unwrap_or("all").to_lowercase()))
                .checked(s.filters.status == status)
                .on_select_tx(move |s: &mut State, tx| {
                    s.filters.menu = None;
                    s.filters.status = status;
                    filter_changed(s, tx);
                }),
        );
    }
    row()
        .w_full()
        .center_y()
        .px(3.0)
        .child(sources.build(k, layer))
        .child(spacer())
        .child(statuses.build(k, layer))
}

fn glyph(source: Source) -> &'static rune::Icon {
    match source {
        Source::Mac => &harbor::MAC,
        Source::Remote => &harbor::SERVER,
        Source::Cloud => &harbor::CLOUD,
    }
}

fn retry(s: &mut State, source: Source) {
    match source {
        Source::Remote => remote::load(s),
        Source::Cloud => cloud::retry(s),
        Source::Mac if !matches!(s.cli, Cli::Ready { .. }) => start_check(s),
        Source::Mac if !s.listing => start_list(s),
        Source::Mac => {}
    }
}

pub(super) fn group(s: &State, k: &Kit, source: Source, count: usize) -> El {
    let badge = match source {
        Source::Mac => None,
        Source::Remote => Some("SSH"),
        Source::Cloud => Some("Preview"),
    };
    let (id, loading, error) = match source {
        Source::Remote => (
            "remote",
            s.remote.loading,
            s.remote.snapshot.error.as_deref(),
        ),
        Source::Cloud => ("cloud", s.cloud.loading, s.cloud.snapshot.error.as_deref()),
        Source::Mac => (
            "local",
            s.listing || matches!(s.cli, Cli::Checking),
            match &s.inventory {
                _ if matches!(s.cli, Cli::Failed { .. } | Cli::Missing) => {
                    Some("Check sbx on This Mac.")
                }
                Inventory::Failed(e) => Some(e.as_str()),
                _ => s.refresh_failed.as_deref(),
            },
        ),
    };
    let refresh_icon = if loading && source != Source::Mac {
        rune_kit::Loader::new().size(12.0).build(k)
    } else {
        icon(&harbor::REFRESH, 14.0).color(k.c.text_muted)
    };
    let reload = row()
        .size(24.0, 24.0)
        .center()
        .radius(6.0)
        .key(match source {
            Source::Mac => "refresh-mac",
            Source::Remote => "refresh-remote",
            Source::Cloud => "refresh-cloud",
        })
        .label(format!("Refresh {}", s.source_label(source)))
        .help(error.map_or_else(
            || format!("Refresh {}", s.source_label(source)),
            str::to_owned,
        ))
        .focusable(true)
        .on_press(move |s: &mut State| retry(s, source))
        .child(refresh_icon);
    let mut block = col().w_full().px(7.0).pt(4.0).child(
        row()
            .w_full()
            .center_y()
            .pt(3.0)
            .gap(6.0)
            .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
            .child(icon(glyph(source), 15.0).color(k.c.text_muted))
            .child(
                text(s.source_label(source).to_owned())
                    .truncate()
                    .min_w(0.0)
                    .shrink()
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted),
            )
            .children(badge.map(|label| {
                text(label)
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .px(4.0)
                    .radius(4.0)
                    .border(1.0, k.c.border_muted)
            }))
            .child(spacer())
            .children((error.is_none() && (!loading || count > 0)).then(|| {
                text(count.to_string())
                    .font(k.ty.small)
                    .color(k.c.text_muted)
            }))
            .child(k.interactive(reload)),
    );
    if let Some(message) = error {
        let access = source == Source::Cloud && cloud::access_error(message);
        let manage =
            source == Source::Remote && s.remote.error != Some(pail_core::cli::ssh::Error::Offline);
        let title = if source == Source::Remote {
            s.remote.error.map_or("Offline", |e| e.title())
        } else if access {
            if message.contains("subscription") {
                "Access required"
            } else {
                "Sign in required"
            }
        } else {
            "Unavailable"
        };
        let action = Button::new(if access || manage { "Details" } else { "Retry" })
            .variant(ButtonVariant::Ghost)
            .disabled(loading)
            .on_press_tx(move |s: &mut State, tx| {
                if manage {
                    remote::manage(s, tx)
                } else if access {
                    s.settings_page = Page::Cloud;
                    open_settings(s, tx);
                } else {
                    retry(s, source)
                }
            })
            .build(k)
            .key(format!("{id}-recovery"));
        block = block.child(
            row()
                .w_full()
                .center_y()
                .radius(7.0)
                .pl(7.0)
                .fill(k.c.warning.bg)
                .child(
                    text(title)
                        .font(k.ty.small)
                        .color(k.c.warning.fg)
                        .grow(1.0)
                        .min_w(0.0)
                        .wrap()
                        .help(message.to_owned()),
                )
                .child(action),
        );
    } else if count == 0 && !s.filtered() {
        block = block.child(
            text(if loading {
                "Loading…"
            } else {
                match source {
                    Source::Remote => "No remote sandboxes",
                    Source::Cloud => "No cloud sandboxes",
                    Source::Mac => "No local sandboxes",
                }
            })
            .key(format!("{id}-empty"))
            .py(7.0)
            .font(k.ty.small)
            .color(k.c.text_muted),
        );
    }
    block
}
