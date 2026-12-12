//! The selected sandbox's published ports: listing them, and publishing and unpublishing one.
//! sbx's listing of sandboxes doesn't include ports, so they're asked for on their own, for the
//! selected sandbox only, whenever it's selected and after each listing.

use super::*;

/// Asks `sbx port ls` for the selected sandbox's ports, in place of any listing still out, as on
/// selecting it and after a change. A list already showing for it stays up until the answer
/// replaces it; one for another sandbox goes, with what was typed for it.
pub(super) fn start_ports(s: &mut State) {
    list_ports(s, true)
}

/// [`start_ports`] after each listing of the sandboxes, except while a listing of the selected
/// sandbox's ports is out: replacing it each time would drop a `sbx port ls` slower than that.
pub(super) fn refresh_ports(s: &mut State) {
    list_ports(s, false)
}

fn list_ports(s: &mut State, again: bool) {
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let path = path.clone();
    let Some(name) = s.selected.clone() else {
        s.ports = None;
        s.ports_of = None;
        return;
    };
    if s.ports_of.as_ref() != Some(&name) {
        s.ports_of = Some(name.clone());
        s.ports = None;
        s.port_listing_out = false;
        s.port_entry = TextEdit::default();
        s.port_error = None;
    } else if s.port_listing_out && !again {
        return;
    }
    s.port_listing_out = true;
    let (ports, attempt) = (s.backend.ports, s.port_listings.next());
    let work = {
        let name = name.clone();
        move || {
            let listed = ports(&path, &name);
            (attempt, name, listed)
        }
    };
    if let Err(message) = in_background(s, "sbx port ls", work, ports_listed) {
        s.port_listing_out = false;
        s.ports = Some((name, Err(message)));
    }
}

/// What `sbx port ls` said, and for which sandbox and listing.
pub(super) type PortsListed = (Attempt, String, Result<Vec<Port>, String>);

/// Applies the latest port listing; an older one a newer has replaced is dropped.
pub(super) fn ports_listed(s: &mut State, (attempt, name, listed): PortsListed, _: &mut Tx) {
    if attempt == s.port_listings.current() {
        s.port_listing_out = false;
        s.ports = Some((name, listed));
    }
}

/// The port field, for typing in.
pub(super) fn port_entry(s: &mut State) -> &mut TextEdit {
    &mut s.port_entry
}

/// Publish, or Return in the port field: publishes what's typed for the selected sandbox, when
/// it's running and what's typed is a port. One change at a time.
pub(super) fn publish_port(s: &mut State, _: &mut Tx) {
    let Some(spec) = ports::spec(&s.port_entry.text) else {
        return;
    };
    let publish = s.backend.publish;
    port_change(s, "sbx port publish", true, move |path, name| {
        publish(path, name, &spec)
    });
}

/// A port's Unpublish: removes that one binding, and not when sbx would remove others with it. A
/// stopped sandbox stays stopped for it.
pub(super) fn unpublish_port(s: &mut State, port: &Port, _: &mut Tx) {
    let alone = match &s.ports {
        Some((name, Ok(all))) if s.selected.as_ref() == Some(name) => port.unpublishes_alone(all),
        _ => false,
    };
    if !alone {
        return;
    }
    let (unpublish, port) = (s.backend.unpublish, port.clone());
    port_change(s, "sbx port unpublish", false, move |path, name| {
        unpublish(path, name, &port)
    });
}

/// Runs `change` for the selected sandbox off the UI thread, then lists its ports again. Only a
/// running sandbox when `needs_running`, and not one stopping, since publishing starts a stopped one.
fn port_change(
    s: &mut State,
    task: &str,
    needs_running: bool,
    change: impl FnOnce(&Path, &str) -> Result<(), String> + Send + 'static,
) {
    if s.port_busy.is_some() {
        return;
    }
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let path = path.clone();
    let Some(name) = selected(s)
        .filter(|sb| !needs_running || (sb.status == "running" && !s.stopping.contains(&sb.name)))
        .map(|sb| sb.name.clone())
    else {
        return;
    };
    s.port_busy = Some(name.clone());
    s.port_error = None;
    let work = {
        let name = name.clone();
        move || {
            let changed = change(&path, &name);
            (name, changed)
        }
    };
    if let Err(message) = in_background(s, task, work, port_changed) {
        s.port_busy = None;
        s.port_error = Some((name, message));
    }
}

/// A done change clears the field, a failed one says why, and either way the ports are listed
/// again, newer than any listing still out.
pub(super) fn port_changed(
    s: &mut State,
    (name, changed): (String, Result<(), String>),
    _: &mut Tx,
) {
    s.port_busy = None;
    let still_selected = s.selected.as_deref() == Some(name.as_str());
    match changed {
        Ok(()) if still_selected => s.port_entry = TextEdit::default(),
        Ok(()) => {}
        Err(message) => s.port_error = Some((name, message)),
    }
    start_ports(s);
}
