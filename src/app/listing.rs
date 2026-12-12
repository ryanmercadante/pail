//! Finding sbx, listing the sandboxes, and refreshing the list: on ⌘R, on the window coming to
//! the front, and on a timer.

use super::*;

/// How often the list refreshes itself, in seconds: often while the window is in front, less
/// often behind other windows. `sbx ls` takes about 0.15 s.
pub(super) const POLL_FRONT: f64 = 5.0;
pub(super) const POLL_BEHIND: f64 = 30.0;
pub(super) const POLL_WAKE: WakeKey = WakeKey::new(1);

/// ⌘R, Retry and the window coming to the front: list again, or look for the CLI again when it
/// wasn't ready, so installing it in Terminal and switching back is enough. A list that's failing
/// looks for it again too, in case sbx moved; the list showing stays up meanwhile. Nothing while a
/// check runs.
pub(super) fn refresh(s: &mut State) {
    let failing = s.refresh_failed.is_some() || matches!(s.inventory, Inventory::Failed(_));
    match s.cli {
        Cli::Checking => {}
        Cli::Ready { .. } if failing => recheck(s),
        Cli::Ready { .. } => start_list(s),
        Cli::Missing | Cli::Failed { .. } => start_check(s),
    }
}

/// Looks for the CLI again without clearing what's showing; the answer lists again.
pub(super) fn recheck(s: &mut State) {
    let (check, attempt) = (s.backend.check, s.checks.next());
    if let Err(message) = in_background(
        s,
        "sbx version",
        move || (attempt, check()),
        |s, answer, _| checked(s, answer),
    ) {
        s.refresh_failed = Some(message);
    }
}

/// Looks for the CLI again, showing Checking until it answers, then lists the sandboxes.
pub(super) fn start_check(s: &mut State) {
    s.cli = Cli::Checking;
    s.inventory = Inventory::Loading;
    s.refresh_failed = None;
    // Drop any listing still out from before.
    s.listings.next();
    s.listing = false;
    let (check, attempt) = (s.backend.check, s.checks.next());
    if let Err(message) = in_background(
        s,
        "sbx version",
        move || (attempt, check()),
        |s, answer, _| checked(s, answer),
    ) {
        s.cli = Cli::Failed { message };
    }
}

pub(super) fn checked(s: &mut State, (attempt, cli): (Attempt, Cli)) {
    if attempt != s.checks.current() {
        return;
    }
    s.cli = cli;
    start_list(s);
    start_account_check(s);
}

/// Asks `sbx ls` for the sandboxes, once the CLI is ready. A list already showing stays up until
/// the answer replaces it. Without a ready CLI there's no listing, so a create that just finished
/// closes its form now rather than wait for one.
pub(super) fn start_list(s: &mut State) {
    let Cli::Ready { path, .. } = &s.cli else {
        finish_create(s);
        return;
    };
    let (list, path, attempt) = (s.backend.list, path.clone(), s.listings.next());
    if !matches!(s.inventory, Inventory::Loaded(_)) {
        s.inventory = Inventory::Loading;
    }
    s.listing = true;
    let started = in_background(
        s,
        "sbx ls",
        move || (attempt, list(&path)),
        |s, answer, tx| {
            if listed(s, answer) {
                let created = finish_create(s);
                // sbx ls doesn't list ports, so they're refreshed with it.
                refresh_ports(s);
                if let Some(name) = created {
                    tx.scroll_into_view(name)
                }
            }
        },
    );
    if let Err(message) = started {
        listed(s, (attempt, Err(message)));
        finish_create(s);
    }
}

/// Applies the latest listing. The selection stays while its sandbox is listed and clears when it
/// goes. The first list to arrive selects its first sandbox. A failure replaces only a list that
/// isn't showing yet; one already up stays, with a note in the sidebar. Being signed out replaces
/// it too, since none of its sandboxes can be used until signing in. False for an answer a newer
/// listing has replaced, which is dropped.
pub(super) fn listed(
    s: &mut State,
    (attempt, answer): (Attempt, Result<Vec<Sandbox>, String>),
) -> bool {
    if attempt != s.listings.current() {
        return false;
    }
    s.listing = false;
    let first = !matches!(s.inventory, Inventory::Loaded(_));
    s.inventory = match answer {
        Ok(list) => Inventory::Loaded(list),
        Err(message) if !first && inventory::trouble(&message) != Trouble::SignedOut => {
            s.refresh_failed = Some(message);
            return true;
        }
        Err(message) => Inventory::Failed(message),
    };
    s.refresh_failed = None;
    let rows = s.inventory.sandboxes();
    s.selected = match s.selected.take() {
        Some(name) if rows.iter().any(|r| r.name == name) => Some(name),
        None if first => rows.first().map(|r| r.name.clone()),
        _ => None,
    };
    true
}

/// Sign In… on the signed-out card: `sbx login` in the terminal app. Coming back to the window
/// checks again.
pub(super) fn docker_sign_in(s: &mut State, tx: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let job = inventory::sign_in_job(path);
    launch(s, job, tx);
}

/// Run Diagnostics… on the card for a daemon that didn't start: `sbx diagnose` in the terminal app.
pub(super) fn diagnose(s: &mut State, tx: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let job = inventory::diagnose_job(path);
    launch(s, job, tx);
}

/// Refreshes the list on a timer, also while Pail is behind other windows, so changes made in
/// Terminal or by `sbx` itself (such as a new sandbox stopping) show up on their own.
pub(super) fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let reopened = s.opening_until.is_some_and(|until| clock >= until);
    if reopened {
        s.opening_until = None
    }
    if !matches!(s.cli, Cli::Ready { .. }) {
        return reopened;
    }
    let due = clock >= s.next_poll;
    if due {
        s.next_poll = clock + if s.focused { POLL_FRONT } else { POLL_BEHIND };
        if !s.listing {
            start_list(s)
        }
    }
    tx.wake_after_key(
        POLL_WAKE,
        std::time::Duration::from_secs_f64(s.next_poll - clock),
    );
    due || reopened
}

/// The window coming to the front refreshes at once, then often; going behind slows refreshing
/// after the one already due.
pub(super) fn focus_changed(s: &mut State, focused: bool, tx: &mut Tx) {
    s.focused = focused;
    if focused {
        refresh(s);
        s.next_poll = tx.clock() + POLL_FRONT;
        // Back from signing in, say.
        if s.settings_open() || !s.accounts.all_stored() {
            start_account_check(s)
        }
        // Back from fixing an env file, say.
        let check = s.backend.env_file;
        if let Some(draft) = s.draft_mut().filter(|d| !d.creating) {
            draft.recheck_env_files(check)
        }
    }
}
