//! The window: the sidebar of sandboxes beside the detail card, its dialogs, and the keys it
//! answers to.

use super::*;

pub(super) const SIDEBAR_DEFAULT: f32 = 240.0;
pub(super) const SIDEBAR_MIN: f32 = 160.0;
pub(super) const SIDEBAR_MAX: f32 = 420.0;
/// The detail card never gets narrower than this.
pub(super) const DETAIL_MIN: f32 = 240.0;
/// Window background showing around the detail card.
pub(super) const INSET: f32 = 8.0;
/// Rune's shell doesn't squeeze the sidebar for a narrow window, so the window itself can't get
/// narrower than the widest sidebar plus the narrowest card.
pub(super) const MIN_WINDOW: (f32, f32) = (SIDEBAR_MAX + DETAIL_MIN + INSET, 400.0);

/// Settings' icon: two sliders.
pub(super) static SETTINGS_ICON: Icon = Icon {
    name: "pail-gear",
    view: 16.0,
    body: r#"<path d="M12.78 6.54 L14.43 6.52 L14.43 9.48 L12.78 9.46 L12.41 10.35 L13.6 11.5 L11.5 13.6 L10.35 12.41 L9.46 12.78 L9.48 14.43 L6.52 14.43 L6.54 12.78 L5.65 12.41 L4.5 13.6 L2.4 11.5 L3.59 10.35 L3.22 9.46 L1.57 9.48 L1.57 6.52 L3.22 6.54 L3.59 5.65 L2.4 4.5 L4.5 2.4 L5.65 3.59 L6.54 3.22 L6.52 1.57 L9.48 1.57 L9.46 3.22 L10.35 3.59 L11.5 2.4 L13.6 4.5 L12.41 5.65Z" stroke="currentColor" stroke-linejoin="round"/><circle cx="8" cy="8" r="2" stroke="currentColor"/>"#,
};

/// New Sandbox's icon: a pencil over an open square, as compose buttons draw it.
pub(super) static NEW_ICON: Icon = Icon {
    name: "pail-new",
    view: 16.0,
    body: r#"<path d="M7.5 2.5H4A1.5 1.5 0 0 0 2.5 4v8A1.5 1.5 0 0 0 4 13.5h8a1.5 1.5 0 0 0 1.5-1.5V8.5" stroke="currentColor" stroke-linecap="round"/><path d="M11.9 2.1a1.3 1.3 0 0 1 1.9 1.9L8.4 9.4 6 10l.6-2.4z" stroke="currentColor" stroke-linejoin="round"/>"#,
};

/// Moves the selection `by` rows, stopping at the ends, or selects the first row when none is,
/// and scrolls it into view. False when there are no rows to move through.
pub(super) fn step_selection(s: &mut State, by: isize, tx: &mut Tx) -> bool {
    let rows = rows(s);
    if rows.is_empty() {
        return false;
    }
    let at = s
        .selected
        .as_deref()
        .and_then(|name| rows.iter().position(|r| r.name == name));
    let next = match at {
        Some(i) => i.saturating_add_signed(by).min(rows.len() - 1),
        None => 0,
    };
    let name = rows[next].name.clone();
    tx.scroll_into_view(name.clone());
    s.selected = Some(name);
    start_card(s);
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
        Modal::Settings | Modal::Remove(_) => return false,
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
    let k = Kit::neutral(s.scheme.dark(cx.system_dark()));
    let mut sidebar = rows(s)
        .iter()
        .fold(Sidebar::new().label("Sandboxes"), |list, sb| {
            let name = sb.name.clone();
            let select = name.clone();
            let shown = if s.stopping.contains(&name) {
                "stopping"
            } else {
                sb.status.as_str()
            };
            let row = SidebarRow::new(name.clone())
                .trailing(status::badge(shown, &k))
                .selected(s.selected.as_deref() == Some(name.as_str()))
                .on_select(move |s: &mut State, _: &mut Tx| {
                    s.selected = Some(select.clone());
                    start_card(s);
                    cancel_new_sandbox(s);
                });
            list.child(row.build(&k).key(name))
        });
    let mut layer = Vec::new();
    let card = match &s.cli {
        Cli::Ready { version, .. } => {
            sidebar = sidebar
                .header(
                    row()
                        .w_full()
                        .pl(8.0)
                        .center_y()
                        .child(
                            text("Sandboxes")
                                .font(k.ty.small_medium)
                                .color(k.c.text_faint)
                                .grow(1.0),
                        )
                        .child(
                            IconButton::new(&NEW_ICON)
                                .variant(IconButtonVariant::Ghost)
                                .label("New Sandbox")
                                .help("New Sandbox (⌘N)")
                                .on_press_tx(new_sandbox)
                                .build(&k)
                                .key("new-sandbox-button"),
                        ),
                )
                .footer(
                    row()
                        .w_full()
                        .gap(8.0)
                        .center_y()
                        .child(
                            col()
                                .gap(2.0)
                                .grow(1.0)
                                .children(s.refresh_failed.as_ref().map(|message| {
                                    text("Couldn't refresh")
                                        .key("refresh-failed")
                                        .font(k.ty.small)
                                        .color(k.c.warning.fg)
                                        .help(message.clone())
                                }))
                                .child(
                                    text(format!("sbx {version}"))
                                        .key("cli-version")
                                        .font(k.ty.small)
                                        .color(k.c.text_faint),
                                ),
                        )
                        .child(
                            IconButton::new(&SETTINGS_ICON)
                                .variant(IconButtonVariant::Ghost)
                                .label("Settings")
                                .help("Settings (⌘,)")
                                .on_press_tx(open_settings)
                                .build(&k)
                                .key("settings-button"),
                        ),
                );
            match &s.modal {
                Modal::NewSandbox(draft) => new_sandbox::dialog(
                    draft,
                    rows(s),
                    &s.accounts,
                    &k,
                    &mut layer,
                    new_sandbox::Actions {
                        access: State::draft_mut,
                        cancel: cancel_new_sandbox,
                        choose: choose_folder,
                        add_folder,
                        add_env_file,
                        create,
                    },
                ),
                Modal::Remove(removal) => remove::dialog(
                    removal,
                    &k,
                    &mut layer,
                    remove::Actions {
                        access: State::removal_mut,
                        cancel: cancel_remove,
                        remove: remove_sandbox,
                    },
                ),
                // Settings shows with or without sbx, below.
                Modal::Settings | Modal::None => {}
            }
            match rows(s) {
                [] => inventory::view(
                    &s.inventory,
                    &k,
                    inventory::Actions {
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
                rows => {
                    let sandbox = s
                        .selected
                        .as_deref()
                        .and_then(|name| rows.iter().find(|r| r.name == name));
                    let failed = |failed: &Option<(String, String)>| {
                        failed
                            .as_ref()
                            .filter(|(name, _)| s.selected.as_ref() == Some(name))
                            .map(|(_, why)| why.clone())
                    };
                    detail::view(
                        sandbox,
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
                                    entry: &s.port_entry,
                                    busy: s.port_busy.is_some(),
                                    stopping: s.stopping.contains(&sb.name),
                                    error: failed(&s.port_error),
                                    edit: port_entry,
                                    publish: publish_port,
                                    unpublish: unpublish_port,
                                },
                                &k,
                            );
                            let blocked = blocked::section(
                                blocked::BlockedHosts {
                                    list: s.blocked.get(&sb.name),
                                    now: jiff::Timestamp::now(),
                                    name: &sb.name,
                                    choosing: held_for(&s.allow_choice, &sb.name),
                                    allowing: held_for(&s.allow_busy, &sb.name),
                                    error: s
                                        .allow_error
                                        .as_ref()
                                        .filter(|(name, _, _)| *name == sb.name)
                                        .map(|(_, target, why)| (target.as_str(), why.as_str())),
                                    ask: ask_allow,
                                    allow: allow_host,
                                    cancel: cancel_allow,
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
                chosen: open_in(s),
                rex_installed: s.rex.is_some(),
                scheme: s.scheme,
                pick_scheme,
                go: settings_page,
                pick: pick_open_in,
                close: close_settings,
            },
            section,
            &k,
            &mut layer,
        );
    }
    let window = SplitView::new(card)
        .sidebar(
            &s.sidebar,
            |s: &mut State| &mut s.sidebar,
            sidebar.build(&k),
        )
        .titlebar_inset(cx.titlebar_inset())
        .frame_inset(INSET)
        .toolbar_in_panel()
        .build(&k);
    rune_kit::root(window, layer)
}

/// The host in `held`, a sandbox's and a host, when it's `sandbox`'s.
fn held_for<'a>(held: &'a Option<(String, String)>, sandbox: &str) -> Option<&'a str> {
    held.as_ref()
        .filter(|(name, _)| name == sandbox)
        .map(|(_, target)| target.as_str())
}
