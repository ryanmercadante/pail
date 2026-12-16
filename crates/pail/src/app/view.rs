//! The window: the sidebar of sandboxes beside the detail card, its dialogs, and the keys it
//! answers to.

use super::*;
use rune::{ScrollSpec, spacer};
use rune_kit::{
    Button, ButtonVariant, TextInput,
    shell::{SidebarToggle, Toolbar},
};

pub(super) const SIDEBAR_DEFAULT: f32 = 242.0;
pub(super) const SIDEBAR_MIN: f32 = 200.0;
pub(super) const SIDEBAR_MAX: f32 = 340.0;
/// The detail card never gets narrower than this.
pub(super) const DETAIL_MIN: f32 = 328.0;
/// Window background showing around the detail card.
pub(super) const INSET: f32 = 0.0;
/// Rune's shell doesn't squeeze the sidebar for a narrow window, so the window itself can't get
/// narrower than the widest sidebar plus the narrowest card.
pub(super) const MIN_WINDOW: (f32, f32) = (SIDEBAR_MAX + DETAIL_MIN + INSET, 400.0);

/// Keep the actual sbx name as the selection and action key, even for a suggested name.
fn display_name(sb: &Sandbox) -> &str {
    if let Some(folder) = sb.workspaces.first().map(Path::new)
        && let Some(agent) = Agent::from_id(&sb.agent)
        && sb.name == new_sandbox::suggested_name(agent, folder)
        && let Some(name) = folder.file_name().and_then(|f| f.to_str())
    {
        return name;
    }
    &sb.name
}

fn select(s: &mut State, key: Option<Selection>, tx: &mut Tx) {
    s.selection_lost = false;
    if let Some(selection) = &key {
        tx.scroll_into_view(selection.key());
    }
    if key != s.selected {
        s.selected = key;
        s.hosts_collapsed = false;
        tx.scroll_to_instant("details-scroll", 0.0, 0.0);
        start_card(s);
    }
}

pub(super) fn filter_changed(s: &mut State, tx: &mut Tx) {
    let key = s
        .selected
        .as_ref()
        .filter(|key| {
            (s.combined() || s.search.text.trim().is_empty()) && visible(s).any(|e| e.matches(key))
        })
        .cloned()
        .or_else(|| visible(s).next().map(Entry::selection));
    select(s, key, tx);
}

fn clear_search(s: &mut State, tx: &mut Tx) {
    s.search = TextEdit::default();
    filter_changed(s, tx);
}

fn search(s: &State, k: &Kit) -> El {
    let input = TextInput::new(&s.search)
        .label("Find a sandbox")
        .placeholder("Find a sandbox")
        .leading_icon(k.glyph.search)
        .width(None)
        .height(34.0);
    let input = if s.search.text.is_empty() {
        input
    } else {
        input.clear_button()
    };
    input
        .on_edit(|s: &mut State| &mut s.search)
        .on_change(filter_changed)
        .on_submit(open_session)
        .on_key(|s: &mut State, ev: &KeyEvent, tx: &mut Tx| match ev.key {
            Key::Escape => {
                clear_search(s, tx);
                true
            }
            Key::Up => step_selection(s, -1, tx),
            Key::Down => step_selection(s, 1, tx),
            _ => false,
        })
        .build(k)
        .key("sandbox-search")
}

fn sidebar(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let matches: Vec<_> = visible(s).collect();
    let combined = s.combined();
    let live = || matches.iter().filter(|e| !s.stale(e.source));
    let footer = if combined {
        format!(
            "{} running · {} total",
            live()
                .filter(|e| e.sb.status.eq_ignore_ascii_case("running"))
                .count(),
            live().count()
        )
    } else {
        String::new()
    };
    let mut list = Sidebar::new()
        .label("Sandboxes")
        .row_gap(2.0)
        .header_gap(if combined { 6.0 } else { 14.0 })
        .header_padding(10.0, 6.0);
    if matches!(s.cli, Cli::Ready { .. }) || s.remote.config.is_some() {
        let version = match &s.cli {
            Cli::Ready { version, .. } => version.as_str(),
            _ => "",
        };
        list = list
            .header(row().w_full().px(6.0).child(search(s, k)))
            .header(if combined {
                filters::controls(s, k, layer)
            } else {
                row()
                    .w_full()
                    .px(12.0)
                    .child(
                        text("Sandboxes")
                            .font(k.ty.small_medium)
                            .color(k.c.text_muted),
                    )
                    .child(spacer())
                    .child(
                        text(matches.len().to_string())
                            .font(k.ty.small)
                            .color(k.c.text_muted),
                    )
            })
            .footer(
                row()
                    .w_full()
                    .center_y()
                    .pt(6.0)
                    .pr(6.0)
                    .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
                    .child(settings_button(k))
                    .child(spacer())
                    .child(
                        text(if combined {
                            footer
                        } else {
                            format!("sbx {version}")
                        })
                        .key(if combined {
                            "live-count"
                        } else {
                            "cli-version"
                        })
                        .truncate()
                        .shrink()
                        .min_w(0.0)
                        .font(k.ty.small)
                        .color(k.c.text_faint),
                    ),
            );
    } else {
        list = list.footer(row().child(settings_button(k)));
    }
    for source in s.sources() {
        if s.filters.source.is_some_and(|f| f != source) {
            continue;
        }
        let group = matches.iter().filter(|e| e.source == source);
        let count = group.clone().count();
        if combined
            && (matches!(s.cli, Cli::Ready { .. }) || s.remote.config.is_some())
            && (count > 0 || !s.filtered() || s.stale(source))
        {
            list = list.child(filters::group(s, k, source, count));
        }
        for &entry in group {
            list = list.child(sandbox_row(s, entry, k));
        }
    }
    if s.filtered() && matches.is_empty() {
        list = list.child(
            text("No matches")
                .key("search-empty")
                .px(12.0)
                .py(8.0)
                .font(k.ty.ui)
                .color(k.c.text_muted),
        );
    }
    list.build(k)
}

fn sandbox_row(s: &State, entry: Entry<'_>, k: &Kit) -> El {
    let source = entry.source;
    let combined = s.combined();
    let sb = entry.sb;
    let key = entry.selection();
    let active = s.selected.as_ref() == Some(&key);
    let status = if s.stale(source) {
        "stale"
    } else if source == Source::Mac && s.stopping.contains(&sb.name) {
        "stopping"
    } else {
        &sb.status
    };
    let name = if combined {
        format!("{} · {}", sb.name, s.source_label(source))
    } else {
        sb.name.clone()
    };
    let agent = Agent::from_id(&sb.agent).map_or(sb.agent.as_str(), |a| a.label());
    let item = row()
        .key(key.key())
        .label(format!("{name}, {agent}, {status}"))
        .help(name)
        .focusable(true)
        .focus_selected(active)
        .on_press_tx(move |s: &mut State, tx| select(s, Some(key.clone()), tx))
        .w_full()
        .h(if combined { 50.0 } else { 60.0 })
        .center_y()
        .px(10.0)
        .gap(10.0)
        .radius(10.0)
        .child(if source == Source::Cloud {
            harbor::source_icon(&sb.name, &harbor::CLOUD, k)
        } else {
            harbor::folder(&sb.name, k)
        })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(3.0)
                .child(
                    text(display_name(sb).to_owned())
                        .key("label")
                        .font(harbor::heading(k, 15.0))
                        .color(if active {
                            k.c.text_accent
                        } else {
                            k.c.text_base
                        })
                        .truncate()
                        .w_full(),
                )
                .child(
                    row()
                        .w_full()
                        .gap(6.0)
                        .center_y()
                        .child(
                            text(agent.to_owned())
                                .font(k.ty.small)
                                .color(k.c.text_muted)
                                .truncate()
                                .shrink()
                                .min_w(0.0),
                        )
                        .child(status::badge(status, k)),
                ),
        );
    k.interactive(if active { item.fill(k.c.pressed) } else { item })
}

fn settings_button(k: &Kit) -> El {
    Button::new("Settings")
        .icon(&harbor::SETTINGS)
        .variant(ButtonVariant::GhostMuted)
        .help("Settings (⌘,)")
        .on_press_tx(open_settings)
        .build(k)
        .key("settings-button")
}

fn toolbar(s: &State, k: &Kit) -> Toolbar {
    let title = if s.combined() {
        let source = s
            .selected
            .as_ref()
            .map(Selection::source)
            .or(s.filters.source);
        source.map_or_else(
            || "All Sandboxes".into(),
            |src| format!("{}   ›   Sandbox details", s.source_label(src)),
        )
    } else {
        "Sandbox details".to_string()
    };
    let mut bar = Toolbar::new().leading(
        text(title)
            .key("detail-source")
            .pl(12.0)
            .shrink()
            .min_w(0.0)
            .truncate()
            .font(k.ty.ui_medium)
            .color(k.c.text_muted),
    );
    if !s.sidebar.is_open() {
        bar = bar.trailing(settings_button(k));
    }
    bar = bar.trailing(
        IconButton::new(&harbor::REFRESH)
            .variant(IconButtonVariant::GhostMuted)
            .label("Refresh")
            .help("Refresh (⌘R)")
            .disabled(matches!(s.cli, Cli::Checking))
            .on_press(|s: &mut State| refresh(s))
            .build(k)
            .key("refresh-button"),
    );
    if matches!(s.cli, Cli::Ready { .. }) {
        bar = bar.trailing(
            Button::new("New Sandbox")
                .icon(&harbor::PLUS)
                .help("New Sandbox (⌘N)")
                .on_press_tx(new_sandbox)
                .build(k)
                .key("new-sandbox-button"),
        );
    }
    bar
}

/// Moves the selection `by` rows, stopping at the ends, or selects the first row when none is,
/// and scrolls it into view. False when there are no rows to move through.
pub(super) fn step_selection(s: &mut State, by: isize, tx: &mut Tx) -> bool {
    let rows: Vec<_> = visible(s).collect();
    if rows.is_empty() {
        return false;
    }
    let at = s
        .selected
        .as_ref()
        .and_then(|key| rows.iter().position(|r| r.matches(key)));
    let next = match at {
        Some(i) => i.saturating_add_signed(by).min(rows.len() - 1),
        None => 0,
    };
    select(s, Some(rows[next].selection()), tx);
    true
}

/// While the list has focus it moves the selection itself; this covers the arrows before
/// anything has focus, such as right after launch.
pub(super) fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() {
        return false;
    }
    match s.modal {
        // Their own controls take keys.
        Modal::Settings(_) | Modal::Remove(_) => return false,
        Modal::Publish | Modal::Unpublish(_) | Modal::Allow(..) => {
            if ev.key == Key::Escape && s.port_busy.is_none() {
                network::cancel(s);
                return true;
            }
            return false;
        }
        // Esc closes the form, also from its name field; not while creating, which
        // `Modal::close` waits for.
        Modal::NewSandbox(_) => {
            if ev.key == Key::Escape {
                s.modal.close()
            }
            return ev.key == Key::Escape;
        }
        Modal::None => {}
    }

    if tx.focused().is_some() {
        return false;
    }
    match ev.key {
        Key::Up => step_selection(s, -1, tx),
        Key::Down => step_selection(s, 1, tx),
        _ => false,
    }
}

pub(super) fn view(s: &State, cx: &mut Cx<State>) -> El {
    menu::sync(s);
    let k = harbor::kit(s.scheme.dark(cx.system_dark()));
    let width = cx.window_size().0
        - if s.sidebar.is_open() {
            s.sidebar.width()
        } else {
            0.0
        };
    let mut layer = Vec::new();
    let card = match &s.cli {
        _ if matches!(s.cli, Cli::Ready { .. }) || s.remote.config.is_some() => {
            match &s.modal {
                Modal::NewSandbox(draft) => new_sandbox::dialog(
                    draft,
                    rows(s),
                    &s.sources()
                        .map(|src| (src, s.source_label(src)))
                        .collect::<Vec<_>>(),
                    &s.accounts,
                    &k,
                    &mut layer,
                    new_sandbox::Actions {
                        access: State::draft_mut,
                        accounts_for_draft,
                        cancel: cancel_new_sandbox,
                        choose: choose_folder,
                        add_folder,
                        add_env_file,
                        create,
                    },
                ),
                Modal::Remove(removal) => remove::dialog(
                    removal,
                    s.combined(),
                    &k,
                    &mut layer,
                    remove::Actions {
                        access: State::removal_mut,
                        cancel: cancel_remove,
                        remove: remove_sandbox,
                    },
                ),
                Modal::Publish | Modal::Unpublish(_) | Modal::Allow(..) => {
                    network::dialog(s, &k, &mut layer)
                }
                Modal::Settings(_) | Modal::None => {}
            }
            match rows(s) {
                _ if let Some(sb) = s.selected_remote() => remote::details(s, &k, width, sb),
                _ if s.filters.source == Some(Source::Remote) && !s.filtered() => {
                    remote::empty(s, &k)
                }
                _ if let Some(sb) = s.selected_cloud() => crate::ui::cloud::details(
                    &k,
                    width,
                    sb,
                    &s.cloud.snapshot,
                    s.cloud.loading,
                    cloud::retry,
                ),
                _ if s.cloud.enabled
                    && s.filters.source == Some(Source::Cloud)
                    && !s.filtered() =>
                {
                    let snapshot = &s.cloud.snapshot;
                    let (title, subtitle) = if s.cloud.loading {
                        ("Checking Docker Cloud…", None)
                    } else if let Some(message) = &snapshot.error {
                        ("Couldn’t load Docker Cloud", Some(message))
                    } else {
                        ("No cloud sandboxes", None)
                    };
                    col()
                        .w_full()
                        .min_h(270.0)
                        .padding(24.0)
                        .center()
                        .gap(12.0)
                        .child(
                            text(title)
                                .font(harbor::heading(&k, 20.0))
                                .color(k.c.text_base),
                        )
                        .children(subtitle.map(|message| settings::description(&k, message)))
                        .child(
                            Button::new("Refresh")
                                .disabled(s.cloud.loading)
                                .on_press(cloud::retry)
                                .build(&k)
                                .key("cloud-reload"),
                        )
                }
                _ if s.filtered() && visible(s).next().is_none() => col()
                    .w_full()
                    .min_h(270.0)
                    .center()
                    .gap(12.0)
                    .child(
                        text("No matching sandboxes")
                            .font(harbor::heading(&k, 20.0))
                            .color(k.c.text_base),
                    )
                    .child(
                        Button::new(if s.filters.status.is_some() {
                            "Clear filters"
                        } else {
                            "Clear search"
                        })
                        .on_press_tx(|s: &mut State, tx| {
                            s.filters.status = None;
                            clear_search(s, tx)
                        })
                        .build(&k)
                        .key("clear-search"),
                    ),
                _ if !matches!(s.cli, Cli::Ready { .. }) => {
                    setup::view(&s.cli, &k, |s: &mut State, _: &mut Tx| start_check(s))
                }
                _ if s.stale(Source::Mac)
                    && let Some(sb) = selected(s) =>
                {
                    col()
                        .w_full()
                        .padding(20.0)
                        .gap(14.0)
                        .child(detail::banner(
                            sb,
                            width,
                            &k,
                            &s.local_updated.map_or_else(
                                || "This Mac".into(),
                                |time| {
                                    format!(
                                        "Last updated {}",
                                        inventory::local_time(time, "%b %-d, %H:%M:%S")
                                    )
                                },
                            ),
                            "stale",
                        ))
                        .child(settings::description(
                            &k,
                            "Refresh This Mac before managing this sandbox.",
                        ))
                }
                [] => inventory::view(
                    &s.inventory,
                    &k,
                    inventory::Actions {
                        new_sandbox,
                        reload: |s, _| refresh(s),
                        sign_in: docker_sign_in,
                        diagnose,
                        app: open_in(s).label(),
                        opening: s.opening(),
                        error: s
                            .open_failed
                            .as_ref()
                            .filter(|(title, _)| {
                                [inventory::SIGN_IN_TITLE, inventory::DIAGNOSE_TITLE]
                                    .contains(&title.as_str())
                            })
                            .map(|(_, why)| why.clone()),
                    },
                ),
                _ => {
                    let sandbox = selected(s);
                    let failed = |failed: &Option<(String, String)>| {
                        failed
                            .as_ref()
                            .filter(|(name, _)| s.local_name() == Some(name.as_str()))
                            .map(|(_, why)| why.clone())
                    };
                    detail::view(
                        sandbox,
                        width,
                        &k,
                        detail::Open {
                            app: open_in(s).label(),
                            opening: s.opening(),
                            opening_shell: s.opening_shell,
                            error: failed(&s.open_failed),
                            press: open_session,
                            shell: open_shell,
                        },
                        detail::Stop {
                            stopping: sandbox.is_some_and(|sb| s.stopping.contains(&sb.name)),
                            error: failed(&s.stop_failed),
                            press: stop_sandbox,
                            remove: ask_remove,
                        },
                        sandbox.map_or_else(Vec::new, |sb| {
                            let ports = ports::section(
                                sb,
                                ports::Ports {
                                    list: s.ports.get(&sb.name),
                                    busy: s.port_busy.is_some(),
                                    stopping: s.stopping.contains(&sb.name),
                                    error: if matches!(s.modal, Modal::Publish) {
                                        None
                                    } else {
                                        failed(&s.port_error)
                                    },
                                    publish: network::publish,
                                    unpublish: network::unpublish,
                                },
                                &k,
                            );
                            let blocked = blocked::section(
                                blocked::BlockedHosts {
                                    list: s.blocked.get(&sb.name),
                                    now: jiff::Timestamp::now(),
                                    name: &sb.name,
                                    collapsed: s.hosts_collapsed,
                                    toggle: |s: &mut State| s.hosts_collapsed = !s.hosts_collapsed,
                                    allowing: held_for(&s.allow_busy, &sb.name),
                                    error: s
                                        .allow_error
                                        .as_ref()
                                        .filter(|(name, _, _)| *name == sb.name)
                                        .map(|(_, target, why)| (target.as_str(), why.as_str())),
                                    ask: ask_allow,
                                },
                                &k,
                            );
                            vec![ports, blocked]
                        }),
                    )
                }
            }
        }
        cli => setup::view(cli, &k, |s: &mut State, _: &mut Tx| start_check(s)),
    };
    if s.settings_open() {
        let sign_in_failed = s
            .open_failed
            .as_ref()
            .filter(|(title, _)| title == accounts::SIGN_IN_TITLE)
            .map(|(_, why)| (Service::OpenAi, why.clone()));
        let section = accounts::section(
            accounts::Section {
                accounts: s.accounts.clone(),
                key: s.key_entry.clone(),
                busy: s.account_busy,
                error: s.account_error.clone().or(sign_in_failed),
                app: open_in(s).label(),
                sign_in,
                use_key,
                key_edit: |s: &mut State| {
                    &mut s
                        .key_entry
                        .get_or_insert_with(|| (Service::OpenAi, TextEdit::default()))
                        .1
                },
                save_key,
                cancel_key,
                remove: remove_account,
                check_again: |s: &mut State, _: &mut Tx| start_account_check(s),
            },
            &k,
        );
        settings::dialog(
            settings::View {
                page: s.settings_page,
                back_to_draft: matches!(s.modal, Modal::Settings(Some(_))),
                chosen: open_in(s),
                rex_installed: s.rex.is_some(),
                scheme: s.scheme,
                pick_scheme,
                go: settings_page,
                pick: pick_open_in,
                close: close_settings,
            },
            section,
            crate::ui::cloud::page(
                &k,
                s.cloud.enabled,
                s.cloud.loading || matches!(s.cli, Cli::Checking),
                &s.cloud.snapshot,
                cloud::toggle,
                cloud::retry,
            ),
            remote::page(s, &k),
            &k,
            &mut layer,
        );
    }
    let main = col()
        .w_full()
        .min_h(0.0)
        .border_sides([1.0, 0.0, 0.0, 0.0], k.c.border_muted)
        .children(s.refresh_failed.as_ref().map(|msg| {
            row()
                .w_full()
                .center_y()
                .px(18.0)
                .py(6.0)
                .gap(10.0)
                .fill(k.c.warning.bg)
                .child(
                    text(if s.combined() {
                        "Couldn’t refresh This Mac"
                    } else {
                        "Couldn't refresh"
                    })
                    .key("refresh-failed")
                    .font(k.ty.small_medium)
                    .color(k.c.warning.fg),
                )
                .child(
                    text(msg.clone())
                        .key("refresh-reason")
                        .help(msg.clone())
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    Button::new("Retry")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| refresh(s))
                        .build(&k)
                        .key("retry-refresh"),
                )
        }))
        .child(
            col()
                .key("details-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(card),
        );
    let window = SplitView::new(main)
        .sidebar(
            &s.sidebar,
            |s: &mut State| &mut s.sidebar,
            sidebar(s, &k, &mut layer),
        )
        .sidebar_padding(0.0, 8.0)
        .sidebar_toggle(SidebarToggle::new().in_header())
        .toolbar(toolbar(s, &k))
        .titlebar_inset(cx.titlebar_inset())
        .frame_inset(INSET)
        .toolbar_in_panel()
        .flat_main(true)
        .build(&k)
        .children(s.sidebar.is_open().then(|| {
            row()
                .key("brand")
                .absolute(89.0, 11.0)
                .gap(7.0)
                .center_y()
                .window_drag()
                .child(harbor::logo())
                .child(
                    text("Pail")
                        .font(harbor::heading(&k, 18.0))
                        .color(k.c.text_base),
                )
        }));
    rune_kit::root(window, layer)
}

/// The host in `held`, a sandbox's and a host, when it's `sandbox`'s.
fn held_for<'a>(held: &'a Option<(String, String)>, sandbox: &str) -> Option<&'a str> {
    held.as_ref()
        .filter(|(name, _)| name == sandbox)
        .map(|(_, target)| target.as_str())
}
