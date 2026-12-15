//! The menu bar's items, greyed out whenever they'd do nothing. The actions check the same
//! [`Enabled`], since the menu bar and its key equivalents reach past dialogs, so a greyed item
//! and its action can't disagree.

use super::*;

/// Which of Pail's menu items can act now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Enabled {
    pub new_sandbox: bool,
    pub settings: bool,
    pub open: bool,
    /// Open Shell, for a sandbox whose agent isn't already a shell.
    pub shell: bool,
    pub stop: bool,
    pub remove: bool,
    pub refresh: bool,
    /// Help's documents, which only the app carries.
    pub license: bool,
    pub notices: bool,
}

/// What can act now. Nothing that changes a sandbox acts behind a dialog, or before sbx is found.
pub(super) fn enabled(s: &State) -> Enabled {
    let free = !s.modal.is_open() && s.filters.menu.is_none();
    let ready = matches!(s.cli, Cli::Ready { .. }) && free;
    let sandbox = selected(s).filter(|_| ready && !s.stale(Source::Mac));
    let stopping = |sb: &Sandbox| s.stopping.contains(&sb.name);
    Enabled {
        new_sandbox: ready,
        settings: free,
        // Not while it stops, nor without its workspace folder, which `sbx run` refuses, nor
        // within Open's cooldown.
        open: sandbox.is_some_and(|sb| !stopping(sb) && !sb.workspace_missing) && !s.opening(),
        shell: sandbox.is_some_and(|sb| {
            !stopping(sb) && !sb.workspace_missing && sb.agent != Agent::Shell.id()
        }) && !s.opening(),
        // Nor while it's being opened, since the Rex session it goes into isn't known yet.
        stop: sandbox.is_some_and(|sb| {
            sb.status == "running" && !stopping(sb) && s.launching.as_ref() != Some(&sb.name)
        }),
        remove: sandbox.is_some_and(|sb| sb.status == "stopped" && !stopping(sb)),
        refresh: !matches!(s.cli, Cli::Checking),
        license: s.documents.license.is_some(),
        notices: s.documents.notices.is_some(),
    }
}

/// The menu bar's items, greyed out as `on` says.
pub(super) fn items(on: Enabled) -> [MenuItem<State>; 10] {
    [
        MenuItem::about("About Pail", show_about),
        MenuItem::new("New Sandbox…", new_sandbox)
            .id("new-sandbox")
            .menu("File")
            .enabled(on.new_sandbox)
            .key_equivalent(shortcuts::parse(shortcuts::NEW_SANDBOX)),
        MenuItem::new("Settings…", open_settings)
            .id("settings")
            .enabled(on.settings)
            .key_equivalent(shortcuts::parse(shortcuts::SETTINGS)),
        MenuItem::new("Open Session", open_session)
            .id("open-session")
            .menu("File")
            .enabled(on.open)
            .key_equivalent(shortcuts::parse(shortcuts::OPEN_SESSION)),
        MenuItem::new("Open Shell", open_shell)
            .id("open-shell")
            .menu("File")
            .enabled(on.shell)
            .key_equivalent(shortcuts::parse(shortcuts::OPEN_SHELL)),
        MenuItem::new("Stop Sandbox", stop_sandbox)
            .id("stop-sandbox")
            .menu("File")
            .enabled(on.stop),
        // No ⌘⌫: as a menu shortcut it would take ⌘⌫ from text fields, this dialog's included.
        MenuItem::new("Remove Sandbox…", ask_remove)
            .id("remove-sandbox")
            .menu("File")
            .enabled(on.remove),
        MenuItem::new("Refresh", |s, _| refresh(s))
            .id("refresh")
            .menu("View")
            .enabled(on.refresh)
            .key_equivalent(shortcuts::parse(shortcuts::REFRESH)),
        MenuItem::new("Pail License", open_license)
            .id("license")
            .menu("Help")
            .enabled(on.license),
        MenuItem::new("Third-Party Notices", open_notices)
            .id("notices")
            .menu("Help")
            .enabled(on.notices),
    ]
}

/// Brings the menu bar in line with the state, when they differ. The view calls it, since it
/// runs after every change. Before the window's menu bar is up, it tries again next frame.
pub(super) fn sync(s: &State) {
    let on = enabled(s);
    if s.menu.get() == Some(on) {
        return;
    }
    match s.handle.set_menu(items(on)) {
        Ok(()) => s.menu.set(Some(on)),
        Err(rune::MenuError::NotRunning) => {}
        Err(e) => {
            // Not again for this state: it would fail the same way every frame.
            s.menu.set(Some(on));
            eprintln!("pail: couldn't update the menu bar: {e}");
        }
    }
}
