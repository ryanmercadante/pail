use super::*;
use rune::{icon, spacer};
use rune_kit::{Button, ButtonVariant, TextInput};
use settings::{description, title};

pub(crate) fn page(s: &State, k: &Kit) -> El {
    let remote = &s.remote;
    let form = &remote.form;
    if form.forgetting {
        let question = format!("Forget {}?", s.source_label(Source::Remote));
        let explanation = "Pail will forget the SSH alias and clear its inventory. Sandboxes on the remote host will keep running.";
        let cancel = Button::new("Cancel")
            .on_press(|s: &mut State| s.remote.form.forgetting = false)
            .build(k)
            .key("remote-cancel");
        let confirm = Button::new("Forget Host")
            .variant(ButtonVariant::Danger)
            .on_press(forget)
            .build(k)
            .key("remote-confirm");
        return col().child(
            col()
                .w_full()
                .gap(12.0)
                .child(title(k, question))
                .child(description(k, explanation))
                .children(
                    form.save_error
                        .then(|| description(k, "Couldn’t save settings. Try again.")),
                )
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(spacer())
                        .child(cancel)
                        .child(confirm),
                ),
        );
    }
    let config = form.config();
    let invalid = !config.alias.is_empty() && !ssh::valid_alias(&config.alias);
    let name = TextInput::new(&form.name)
        .label("Display name")
        .width(None)
        .height(34.0)
        .on_edit(|s: &mut State| &mut s.remote.form.name)
        .invalid(!config.valid_name())
        .build(k)
        .key("remote-name");
    let alias = TextInput::new(&form.alias)
        .label("SSH alias")
        .placeholder("dev-server")
        .width(None)
        .height(34.0)
        .on_edit(|s: &mut State| &mut s.remote.form.alias)
        .on_change(|s: &mut State, _| {
            s.remote.tests.next();
            s.remote.form.testing = false;
            s.remote.form.tested = None;
        })
        .invalid(invalid)
        .build(k)
        .key("remote-alias");
    let current = remote
        .config
        .as_ref()
        .is_some_and(|c| c.alias == config.alias);
    let testing = form.testing || (current && remote.loading);
    let failure = match &form.tested {
        Some(Err(e)) => Some(*e),
        None if current && !testing => remote.error,
        _ => None,
    };
    let count = match &form.tested {
        Some(Ok(read)) => Some(read.rows.len()),
        None if current && !testing && remote.error.is_none() => remote
            .snapshot
            .last_success
            .map(|_| remote.snapshot.sandboxes.len()),
        _ => None,
    };
    let mut summary = col()
        .w_full()
        .gap(7.0)
        .padding(12.0)
        .radius(9.0)
        .fill(k.c.layer_01);
    let failed = match failure {
        Some(Error::Helper | Error::Command | Error::Protocol) => 1,
        Some(Error::Sbx | Error::SignedOut) => 2,
        _ => 0,
    };
    for (i, label) in ["SSH connection", "pail-server", "Sandbox inventory"]
        .into_iter()
        .enumerate()
    {
        let (value, color) = if let Some(n) = count {
            (
                match i {
                    0 => "Connected".into(),
                    1 => "Ready".into(),
                    _ => format!("{n} found"),
                },
                k.c.success.fg,
            )
        } else if failure.is_some() && i < failed {
            (
                if i == 0 { "Connected" } else { "Ready" }.into(),
                k.c.success.fg,
            )
        } else if let Some(e) = failure
            && i == failed
        {
            (e.title().into(), k.c.danger.fg)
        } else if testing {
            ("Checking…".into(), k.c.text_accent)
        } else {
            ("—".into(), k.c.text_muted)
        };
        summary = summary.child(
            row()
                .w_full()
                .center_y()
                .child(description(k, label))
                .child(spacer())
                .child(
                    text(value)
                        .font(k.ty.small_medium)
                        .color(color)
                        .key(format!("remote-check-{i}")),
                ),
        );
    }
    let hint = if form.save_error {
        "Couldn’t save settings. Try again."
    } else if invalid {
        Error::Alias.message()
    } else if !config.valid_name() {
        "Enter a display name of 1–22 characters."
    } else if let Some(e) = failure {
        e.message()
    } else if testing {
        "Checking the SSH connection and reading the sandbox inventory…"
    } else if count.is_some() {
        if current {
            "Pail refreshes when you return to the window or press ⌘R."
        } else {
            "Connection verified. Save this host to show its sandboxes in the sidebar."
        }
    } else {
        "On the remote host, check sbx ls and install pail-server at ~/.local/bin/pail-server."
    };
    let buttons = row()
        .w_full()
        .gap(6.0)
        .center_y()
        .children(remote.config.is_some().then(|| {
            Button::new("Forget Host…")
                .variant(ButtonVariant::GhostMuted)
                .on_press(|s: &mut State| s.remote.form.forgetting = true)
                .build(k)
                .key("remote-forget")
        }))
        .child(spacer())
        .child(
            Button::new(if testing {
                "Testing…"
            } else {
                "Test connection"
            })
            .disabled(testing || !ssh::valid_alias(&config.alias))
            .on_press(test)
            .build(k)
            .key("remote-test"),
        )
        .child(
            Button::new(if remote.config.is_some() {
                "Save"
            } else {
                "Connect"
            })
            .variant(ButtonVariant::Submit)
            .disabled(!remote.can_save())
            .on_press(save)
            .build(k)
            .key("remote-save"),
        );
    let intro = "View sandboxes on a Mac or Linux host using a trusted SSH alias from ~/.ssh/config. Access is read-only.";
    let field = |label: &str, input: El| {
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(5.0)
            .child(title(k, label))
            .child(input)
    };
    col().child(
        col()
            .w_full()
            .gap(14.0)
            .child(description(k, intro))
            .child(
                row()
                    .w_full()
                    .gap(12.0)
                    .child(field("Display name", name))
                    .child(field("SSH alias", alias)),
            )
            .child(summary)
            .child(description(k, hint).selectable(true).key("remote-hint"))
            .child(buttons),
    )
}

fn refresh(remote: &Remote, k: &Kit) -> El {
    Button::new(if remote.error.is_some() {
        "Retry"
    } else {
        "Refresh"
    })
    .variant(ButtonVariant::GhostMuted)
    .icon(&harbor::REFRESH)
    .disabled(remote.loading)
    .on_press(load)
    .build(k)
    .key("remote-reload")
}

fn settings_button(k: &Kit) -> El {
    Button::new("Manage")
        .variant(ButtonVariant::Neutral)
        .on_press_tx(manage)
        .build(k)
        .key("remote-manage")
}

pub(crate) fn empty(s: &State, k: &Kit) -> El {
    let remote = &s.remote;
    let (heading, message) = if remote.loading {
        ("Connecting over SSH…", "Reading the sandbox inventory.")
    } else if let Some(e) = remote.error {
        (e.title(), e.message())
    } else if !remote.snapshot.sandboxes.is_empty() {
        (
            "Select a sandbox",
            "Choose a remote sandbox in the sidebar to see its details.",
        )
    } else {
        (
            "No remote sandboxes",
            "Sandboxes created on the remote host will appear here.",
        )
    };
    col()
        .w_full()
        .min_h(270.0)
        .center()
        .padding(22.0)
        .gap(12.0)
        .child(icon(&harbor::SERVER, 32.0).color(k.c.text_muted))
        .child(
            text(heading)
                .font(harbor::heading(k, 20.0))
                .color(k.c.text_base),
        )
        .child(description(k, message))
        .child(
            row()
                .gap(8.0)
                .child(settings_button(k))
                .child(refresh(remote, k)),
        )
}

pub(crate) fn details(s: &State, k: &Kit, width: f32, sb: &Sandbox) -> El {
    let remote = &s.remote;
    let host = remote.config.as_ref().expect("remote selection has a host");
    let stamp = inventory::updated(&remote.snapshot).unwrap_or_default();
    let stale = remote.error.is_some();
    let workspace = sb.folders().join(", ");
    let agent = Agent::from_id(&sb.agent).map_or(sb.agent.as_str(), |a| a.label());
    let created = sb
        .created_at
        .parse::<jiff::Timestamp>()
        .map(|t| inventory::local_time(t, "%b %-d, %Y · %H:%M"))
        .unwrap_or_else(|_| sb.created_at.clone());
    let mut fields = vec![
        ("Agent", agent),
        ("Workspace", workspace.as_str()),
        ("Created", &created),
        ("Sandbox ID", &sb.id),
    ];
    if stale {
        fields.insert(0, ("Last status", &sb.status));
    }
    let mut card = col()
        .key("remote-details")
        .w_full()
        .padding(if width >= 500.0 { 24.0 } else { 16.0 })
        .gap(16.0)
        .child(detail::banner(
            sb,
            width,
            k,
            &workspace,
            if stale { "stale" } else { &sb.status },
        ));
    let hostbar = row()
        .w_full()
        .center_y()
        .padding(12.0)
        .gap(10.0)
        .radius(10.0)
        .fill(if stale { k.c.warning.bg } else { k.c.layer_01 })
        .child(icon(&harbor::SERVER, 24.0).color(k.c.icon_base))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(9.0)
                        .child(
                            text(host.name.clone())
                                .font(k.ty.ui_medium)
                                .color(k.c.text_base)
                                .shrink()
                                .min_w(0.0)
                                .truncate(),
                        )
                        .child(
                            text(if remote.loading {
                                "Checking…"
                            } else if let Some(e) = remote.error {
                                e.title()
                            } else {
                                "Connected"
                            })
                            .font(k.ty.small_medium)
                            .color(if stale {
                                k.c.warning.fg
                            } else {
                                k.c.success.fg
                            }),
                        ),
                )
                .child(description(k, format!("SSH · {}", host.alias)).truncate()),
        )
        .child(settings_button(k));
    card = card.child(hostbar);
    if stale {
        card = card.child(
            description(
                k,
                format!("Last updated {stamp}. These sandboxes are excluded from live counts."),
            )
            .key("remote-stale"),
        );
    }
    card.child(
        harbor::section(
            k,
            &harbor::SERVER,
            if stale {
                "Last known details"
            } else {
                "Remote sandbox"
            },
            None,
        )
        .child(spacer())
        .child(description(k, "Read only")),
    )
    .child(inventory::fields(k, &fields))
    .child(description(
        k,
        format!(
            "To open a shell or stop this sandbox, use sbx on {}.",
            host.name
        ),
    ))
    .child(
        row()
            .w_full()
            .center_y()
            .children(
                (!stale).then(|| description(k, format!("Updated {stamp}")).key("remote-updated")),
            )
            .child(spacer())
            .child(refresh(remote, k)),
    )
}
