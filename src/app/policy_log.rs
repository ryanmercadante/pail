//! The selected sandbox's blocked hosts, from `sbx policy log`, asked for on their own like its
//! ports, whenever it's selected and after each listing.

use super::*;

/// Asks `sbx policy log` for the selected sandbox, in place of any listing still out, as on
/// selecting it.
pub(super) fn start_blocked(s: &mut State) {
    list_blocked(s, true)
}

/// [`start_blocked`] after each listing of the sandboxes, except while one is out.
pub(super) fn refresh_blocked(s: &mut State) {
    list_blocked(s, false)
}

fn list_blocked(s: &mut State, again: bool) {
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let path = path.clone();
    let Some(name) = s.selected.clone() else {
        s.blocked.clear();
        return;
    };
    let Some((attempt, _)) = s.blocked.start(&name, again) else {
        return;
    };
    let log = s.backend.policy_log;
    let work = move || (attempt, log(&path, &name));
    let logged = |s: &mut State, (attempt, log), _: &mut Tx| s.blocked.answered(attempt, log);
    if let Err(message) = in_background(s, "sbx policy log", work, logged) {
        s.blocked.answered(attempt, Err(message));
    }
}
