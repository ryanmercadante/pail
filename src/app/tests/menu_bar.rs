//! The menu bar greys out what can't act, and brings it back once it can. Headless runs have no
//! menu bar, so these check what the view hands it, which the actions check too.

use super::*;
use menu::Enabled;

/// What the menu bar enables once frames have drawn.
fn shown(rt: &mut Runtime<State>) -> Enabled {
    settle(rt);
    menu::enabled(&rt.state)
}

/// Enabled with only the sandbox items given on, besides New Sandbox, Settings and Refresh.
fn listed(open: bool, stop: bool, remove: bool) -> Enabled {
    Enabled { new_sandbox: true, settings: true, open, stop, remove, refresh: true }
}

const BEHIND_A_DIALOG: Enabled = Enabled { refresh: true, ..ALL_OFF };
const ALL_OFF: Enabled = Enabled { new_sandbox: false, settings: false, open: false, stop: false, remove: false, refresh: false };

#[test]
fn the_menu_bar_greys_out_what_cant_act_now() {
    let mut rt = runtime((900.0, 600.0));
    rt.update(|s, _| s.selected = None);
    assert_eq!(shown(&mut rt), listed(false, false, false), "nothing selected");

    click(&mut rt, LONG_NAME);
    assert_eq!(shown(&mut rt), listed(true, true, false), "running");
    rt.update(|s, _| { s.stopping.insert(LONG_NAME.into()); });
    assert_eq!(shown(&mut rt), listed(false, false, false), "stopping");
    rt.update(|s, _| { s.stopping.clear(); });

    click(&mut rt, "codex-pail");
    assert_eq!(shown(&mut rt), listed(true, false, true), "stopped");
    rt.update(|s, _| missing_workspace(s, "codex-pail"));
    assert_eq!(shown(&mut rt), listed(false, false, true), "its workspace folder is missing");

    click(&mut rt, "claude-api-server");
    assert_eq!(shown(&mut rt), listed(true, false, false), "creating");

    type Opener = (&'static str, fn(&mut State, &mut Tx));
    let dialogs: [Opener; 2] = [("New Sandbox", new_sandbox), ("Settings", open_settings)];
    for (dialog, open) in dialogs {
        click(&mut rt, LONG_NAME);
        rt.update(open);
        assert_eq!(shown(&mut rt), BEHIND_A_DIALOG, "behind {dialog}");
        rt.update(|s, _| s.modal.close());
        assert_eq!(shown(&mut rt), listed(true, true, false), "{dialog} closed");
    }
    click(&mut rt, "codex-pail");
    rt.update(ask_remove);
    assert_eq!(shown(&mut rt), BEHIND_A_DIALOG, "behind Remove");

    rt.update(|s, _| { s.modal.close(); s.cli = Cli::Checking; });
    assert_eq!(shown(&mut rt), Enabled { settings: true, ..ALL_OFF }, "while sbx is being looked for");
}

#[test]
fn open_stays_greyed_out_through_its_cooldown() {
    let mut rt = runtime((900.0, 600.0));
    let dir = scripts_dir(&mut rt, "menu-cooldown");
    click(&mut rt, LONG_NAME);
    rt.update(open_session);
    rt.frame(1.0 / 60.0);
    assert!(!menu::enabled(&rt.state).open, "Open waits out its cooldown");
    wait_until(&mut rt, |s| s.opening_until.is_none());
    assert!(shown(&mut rt).open, "and comes back after it");
    let _ = std::fs::remove_dir_all(&dir);
}
