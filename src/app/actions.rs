//! What can be done to the selected sandbox: open its agent's session, stop it, remove it.

use super::*;

/// How long Open in Terminal stays disabled after a press, so a double-click opens one window.
pub(super) const OPEN_COOLDOWN: f64 = 2.0;
pub(super) const OPEN_WAKE: WakeKey = WakeKey::new(2);
/// How soon after opening the list refreshes, to show a stopped sandbox starting, since Pail is
/// then behind Terminal and refreshing slowly.
pub(super) const OPEN_REFRESH: f64 = 3.0;

/// Open: opens the selected sandbox's agent in Terminal or Rex, when the menu bar's Open Session
/// is enabled.
pub(super) fn open_session(s: &mut State, tx: &mut Tx) {
    if !menu::enabled(s).open {
        return;
    }
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let Some(sandbox) = selected(s) else { return };
    let job = session::Job::agent(path, sandbox);
    s.opening_shell = false;
    launch(s, job, tx);
}

/// Open Shell: a bash shell in the selected sandbox, beside its agent, in Terminal or Rex, when
/// the menu bar's Open Shell is enabled. In Rex it's a tab of the sandbox's session, so Stop
/// closes it with the agent's.
pub(super) fn open_shell(s: &mut State, tx: &mut Tx) {
    if !menu::enabled(s).shell {
        return;
    }
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let Some(sandbox) = selected(s) else { return };
    let job = session::Job::shell(path, sandbox);
    s.opening_shell = true;
    launch(s, job, tx);
}

/// Runs `job` in the app chosen in Settings, off the UI thread, then brings that app to the
/// front. Pressing again within [`OPEN_COOLDOWN`] seconds, or before it's open, does nothing. A
/// failure is kept under the job's title, which for an agent is its sandbox's name.
pub(super) fn launch(s: &mut State, job: session::Job, tx: &mut Tx) {
    if s.opening() {
        return;
    }
    let (dir, rex, app) = (s.scripts.clone(), s.rex.clone(), open_in(s));
    let until = tx.clock() + OPEN_COOLDOWN;
    s.opening_until = Some(until);
    s.open_failed = None;
    tx.wake_after_key(OPEN_WAKE, std::time::Duration::from_secs_f64(OPEN_COOLDOWN));
    let title = job.title.clone();
    s.launching = Some(title.clone());
    // Each way ends with something for macOS to open: Terminal's script, or Rex itself.
    let work = move || {
        let opened = match (app, rex) {
            (OpenIn::Rex, Some(rex)) => rex::open(&rex.cli, &job)
                .map(|session| (rex.app, Some(session)))
                .map_err(|e| format!("Rex didn't open the session: {e}")),
            _ => session::write(&dir, &job)
                .map(|script| (script, None))
                .map_err(|e| format!("Couldn't write the script for Terminal: {e}")),
        };
        (job.title, opened)
    };
    if let Err(message) = in_background(s, "open session", work, opened) {
        s.launching = None;
        s.open_failed = Some((title, message));
    }
}

/// What opening came back with: the job's title, and what for macOS to open with the Rex session
/// it went into, if it did.
pub(super) type Opened = (String, Result<(PathBuf, Option<String>), String>);

pub(super) fn opened(s: &mut State, (name, opened): Opened, tx: &mut Tx) {
    s.launching = None;
    let opened = opened.and_then(|(path, session)| {
        tx.open_path(&path)
            .map(|()| session)
            .map_err(|e| format!("Couldn't open {}: {e:?}", path.display()))
    });
    match opened {
        Ok(session) => {
            if let Some(session) = session {
                s.rex_sessions.insert(name, session);
            }
            s.next_poll = s.next_poll.min(tx.clock() + OPEN_REFRESH);
        }
        Err(message) => s.open_failed = Some((name, message)),
    }
}

/// Stop: runs `sbx stop` for the selected sandbox, when it's running, then lists the sandboxes
/// again so it shows as sbx sees it. Pressing again while it stops does nothing. Stopping ends the
/// agents' tabs but Rex keeps their session, so the session Pail opened the sandbox in closes too
/// once it's empty, still as part of stopping, so Open can't add a tab to it as it goes.
pub(super) fn stop_sandbox(s: &mut State, _: &mut Tx) {
    if !menu::enabled(s).stop {
        return;
    }
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let Some(sandbox) = selected(s) else { return };
    let (stop, path, name) = (s.backend.stop, path.clone(), sandbox.name.clone());
    let close = s
        .rex
        .as_ref()
        .zip(s.rex_sessions.get(&name))
        .map(|(rex, session)| {
            (
                s.backend.close_rex_session,
                rex.cli.clone(),
                session.clone(),
            )
        });
    s.stopping.insert(name.clone());
    s.stop_failed = None;
    let work = {
        let name = name.clone();
        move || {
            let stopped = stop(&path, &name);
            if let (Ok(()), Some((close, cli, session))) = (&stopped, close)
                && let Err(message) = close(&cli, &session)
            {
                eprintln!("pail: couldn't close the stopped sandbox's Rex session: {message}");
            }
            (name, stopped)
        }
    };
    if let Err(message) = in_background(s, "sbx stop", work, stopped) {
        s.stopping.remove(&name);
        s.stop_failed = Some((name, message));
    }
}

/// What a Stop came back with: the sandbox, and whether `sbx stop` stopped it.
pub(super) type Stopped = (String, Result<(), String>);

/// Shows a stopped sandbox as stopped, as sbx just said, or why it didn't stop, then lists again
/// for the rest. The listing starts now, so it's newer than any still out, which it replaces.
pub(super) fn stopped(s: &mut State, (name, stopped): Stopped, _: &mut Tx) {
    s.stopping.remove(&name);
    match stopped {
        Ok(()) => {
            s.rex_sessions.remove(&name);
            if let Inventory::Loaded(list) = &mut s.inventory
                && let Some(sandbox) = list.iter_mut().find(|sb| sb.name == name)
            {
                sandbox.status = "stopped".into();
            }
        }
        Err(message) => s.stop_failed = Some((name, message)),
    }
    start_list(s);
}

/// Remove…: asks to confirm removing the selected sandbox, when it's stopped. Not over another
/// dialog.
pub(super) fn ask_remove(s: &mut State, tx: &mut Tx) {
    if !menu::enabled(s).remove {
        return;
    }
    let Some(sandbox) = selected(s) else { return };
    let removal = remove::Removal::new(sandbox);
    s.modal = Modal::Remove(removal);
    tx.focus("remove-name", false);
}

/// Cancel, Esc or a click outside, except while `sbx rm` runs.
pub(super) fn cancel_remove(s: &mut State) {
    if s.removal().is_some() {
        s.modal.close()
    }
}

/// Remove, once the sandbox's name is typed: runs `sbx rm` for it, if it's still stopped. Pressing
/// again while it runs does nothing.
pub(super) fn remove_sandbox(s: &mut State, _: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let (list, remove, path) = (s.backend.list, s.backend.remove, path.clone());
    let Some(removal) = s.removal_mut().filter(|r| r.confirmed()) else {
        return;
    };
    removal.removing = true;
    removal.error = None;
    let name = removal.name.clone();
    if let Err(message) = in_background(
        s,
        "sbx rm",
        move || {
            let removed = still_stopped(list(&path), &name).and_then(|()| remove(&path, &name));
            (name, removed)
        },
        removed,
    ) && let Some(removal) = s.removal_mut()
    {
        removal.removing = false;
        removal.error = Some(message);
    }
}

/// Whether the sandbox named `name` is stopped, as sbx lists it just before `sbx rm`. The dialog
/// opened for a stopped one, but it can start since, from a terminal or a slow Open, and `sbx rm
/// --force` would remove it running. One sbx no longer lists is left for `sbx rm` to say so.
fn still_stopped(listed: Result<Vec<Sandbox>, String>, name: &str) -> Result<(), String> {
    match listed?.into_iter().find(|sb| sb.name == name) {
        Some(sb) if sb.status != "stopped" => Err(format!(
            "{name} is {} now. Stop it first, then remove it.",
            sb.status
        )),
        _ => Ok(()),
    }
}

/// A removed sandbox leaves the list at once, as sbx just said, and the dialog closes. A failure
/// keeps the dialog, saying why. Either way the list refreshes, newer than any listing still out.
pub(super) fn removed(s: &mut State, (name, removed): (String, Result<(), String>), _: &mut Tx) {
    match removed {
        Ok(()) => {
            s.modal = Modal::None;
            s.rex_sessions.remove(&name);
            if let Inventory::Loaded(list) = &mut s.inventory {
                list.retain(|sb| sb.name != name)
            }
            if s.selected.as_deref() == Some(name.as_str()) {
                s.selected = None
            }
        }
        Err(message) => {
            if let Some(removal) = s.removal_mut() {
                removal.removing = false;
                removal.error = Some(message);
            }
        }
    }
    start_list(s);
}
