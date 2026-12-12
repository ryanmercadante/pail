//! The selected sandbox's blocked hosts: from `sbx policy log`, with where each shown one stands
//! now, from `sbx policy check`, asked for on their own like its ports, whenever it's selected and
//! after each listing. Allow adds a rule for one, with `sbx policy allow`.

use super::*;
use crate::policy::{Blocked, Scope, Standing};

/// Asks sbx for the selected sandbox's blocked hosts, in place of any listing still out, as on
/// selecting it and after an Allow.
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
    let Some(sandbox) = selected(s) else {
        s.blocked.clear();
        return;
    };
    // Anything logged before is another sandbox's, removed, that had its name.
    let (name, since) = (sandbox.name.clone(), sandbox.created_at.parse().ok());
    let Some((attempt, changed)) = s.blocked.start(&name, again) else {
        return;
    };
    if changed {
        s.allow_choice = None;
        s.allow_error = None;
    }
    let (log, check) = (s.backend.policy_log, s.backend.policy_check);
    let work = move || {
        let blocked = log(&path, &name)
            .map(|log| log.blocked_now(since, |target| check(&path, &name, target)));
        (attempt, blocked)
    };
    let listed =
        |s: &mut State, (attempt, blocked), _: &mut Tx| s.blocked.answered(attempt, blocked);
    if let Err(message) = in_background(s, "sbx policy log", work, listed) {
        s.blocked.answered(attempt, Err(message));
    }
}

/// Allow…: asks which sandboxes to allow `target`, as logged, for.
pub(super) fn ask_allow(s: &mut State, target: &str) {
    if s.allow_busy.is_none() {
        s.allow_choice = s.selected.clone().map(|name| (name, target.to_owned()));
        s.allow_error = None;
    }
}

pub(super) fn cancel_allow(s: &mut State) {
    s.allow_choice = None;
}

/// This Sandbox or Every Sandbox: adds a rule allowing `target` for the selected sandbox or every
/// one, then checks its hosts again, so it shows as allowed. One at a time, and only a host sbx
/// logged as blocked for it, spelled literally, that no deny rule refuses.
pub(super) fn allow_host(s: &mut State, target: &str, scope: Scope, _: &mut Tx) {
    if s.allow_busy.is_some() || !policy::allowable(target) {
        return;
    }
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let path = path.clone();
    let Some(name) = s.selected.clone() else {
        return;
    };
    // Logged as blocked, and not by a deny rule, which wins over any allow.
    let logged = |list: &Vec<Blocked>| {
        list.iter().any(|b| {
            b.target == target && matches!(b.standing, Standing::Refused | Standing::Unchecked)
        })
    };
    if !s
        .blocked
        .get(&name)
        .is_some_and(|list| list.as_ref().is_ok_and(logged))
    {
        return;
    }
    let (allow, target) = (s.backend.allow_host, target.to_owned());
    s.allow_choice = None;
    s.allow_error = None;
    s.allow_busy = Some((name.clone(), target.clone()));
    let work = {
        let (name, target) = (name.clone(), target.clone());
        move || {
            let allowed = allow(&path, &name, &target, scope);
            (name, target, allowed)
        }
    };
    if let Err(message) = in_background(s, "sbx policy allow", work, host_allowed) {
        s.allow_busy = None;
        s.allow_error = Some((name, target, message));
    }
}

/// What an Allow came back with: the sandbox, the host, and whether sbx added the rule.
pub(super) type HostAllowed = (String, String, Result<(), String>);

fn host_allowed(s: &mut State, (name, target, allowed): HostAllowed, _: &mut Tx) {
    s.allow_busy = None;
    if s.selected.as_deref() == Some(name.as_str()) {
        start_blocked(s);
    }
    if let Err(message) = allowed {
        s.allow_error = Some((name, target, message));
    }
}
