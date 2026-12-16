//! Headless UI tests, run through the same app spec as a launch, with stand-ins for `sbx`.
//! The helpers here are shared; each file covers one area.

mod account;
mod actions;
mod blocked;
mod cloud;
mod create;
mod listing;
mod menu_bar;
mod ports;
mod preferences;
mod recovery;
mod remote_host;
mod window;

use super::*;
use crate::ui::accounts::Account;
use pail_core::agent::Agent;
use rune::{Env, Runtime};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};
use std::thread::ThreadId;
use std::time::Duration;

const LONG_NAME: &str = "codex-docker-sandboxes-desktop-manager-experiment";

fn samples() -> Vec<Sandbox> {
    sandbox::samples()
}

fn list_samples(_: &Path) -> Result<Vec<Sandbox>, String> {
    Ok(samples())
}

fn create_ok(_: &Path, _: &Request) -> Result<(), String> {
    Ok(())
}

/// The parts of a backend that never touch this Mac: no Rex, and settings kept in memory.
fn offline() -> Backend {
    Backend {
        check: sample_ready,
        list: list_samples,
        list_remote: |_| Ok(Vec::new()),
        list_cloud: |_| Ok(Vec::new()),
        create: create_ok,
        is_repo: |_| false,
        env_file: pail_core::env_file::check,
        host: || SAMPLE_HOST,
        stop: |_, _| Ok(()),
        remove: |_, _| Ok(()),
        ports: |_, _| Ok(Vec::new()),
        policy_log: |_, _| Ok(pail_core::policy::Log::default()),
        policy_check: |_, _, _| Ok(pail_core::policy::Check::default()),
        allow_host: |_, _, _, _| Ok(()),
        publish: |_, _, _| Ok(()),
        unpublish: |_, _, _| Ok(()),
        accounts: |_| Ok(sbx::Accounts::new()),
        save_key: |_, _, _| Ok(()),
        remove_account: |_, _| Ok(()),
        find_rex: || None,
        close_rex_session: |_, _| Ok(()),
        prefs: Prefs::memory,
        documents: Documents::default,
    }
}

fn loaded(s: &State) -> bool {
    matches!(s.inventory, Inventory::Loaded(_))
}

/// The app once `sbx ls` has listed the samples, through the same background calls as a launch.
fn runtime(size: (f32, f32)) -> Runtime<State> {
    let mut rt = launch(size, sample_ready);
    wait_until(&mut rt, loaded);
    assert_eq!(rt.state.inventory.sandboxes()[0].name, LONG_NAME);
    rt
}

/// The app just launched, with `check` standing in for finding the CLI and the samples listed.
fn launch(size: (f32, f32), check: fn() -> Cli) -> Runtime<State> {
    launch_with(
        size,
        Backend {
            check,
            list: list_samples,
            create: create_ok,
            ..offline()
        },
    )
}

fn launch_with(size: (f32, f32), backend: Backend) -> Runtime<State> {
    let mut rt = app_with(backend).headless_runtime_with_on_ready(
        size,
        Env {
            system_dark: true,
            scale: 2.0,
        },
    );
    rt.frame(0.0);
    rt
}

/// Runs frames until the background check's answer satisfies `done`.
fn wait_for(rt: &mut Runtime<State>, done: impl Fn(&Cli) -> bool) {
    wait_until(rt, |s| done(&s.cli));
}

/// Runs frames until background answers leave the state satisfying `done`.
fn wait_until(rt: &mut Runtime<State>, done: impl Fn(&State) -> bool) {
    let start = std::time::Instant::now();
    while !done(&rt.state) {
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "still {:?} with {:?}",
            rt.state.cli,
            rt.state.inventory
        );
        std::thread::sleep(Duration::from_millis(2));
        rt.frame(1.0 / 60.0);
    }
    settle(rt);
}

fn settle(rt: &mut Runtime<State>) {
    for _ in 0..90 {
        rt.frame(1.0 / 60.0);
    }
}

fn resize(rt: &mut Runtime<State>, size: (f32, f32)) {
    rt.set_viewport(size, 2.0);
    settle(rt);
}

fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] {
    rt.presented(key).unwrap().0
}

/// The first text drawn by an element whose keys end with `keys` (`"setup/title"`), ignoring
/// the unkeyed elements between them, which Rune's paths list as `#0`, `#1`, ...
fn text_of(rt: &Runtime<State>, keys: &str) -> Option<String> {
    let want: Vec<&str> = keys.split('/').collect();
    rt.elements()
        .into_iter()
        .filter(|e| {
            e.path
                .split('/')
                .filter(|seg| !seg.starts_with('#'))
                .collect::<Vec<_>>()
                .ends_with(&want)
        })
        .find_map(|e| e.text)
}

fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt);
}

fn click(rt: &mut Runtime<State>, key: &str) {
    let (x, y) = rt.find(key).unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(rt);
}

/// The card shows `sb`'s name, workspaces and agent.
fn assert_shows(rt: &Runtime<State>, sb: &Sandbox) {
    let workspaces = if sb.workspaces.is_empty() {
        "No workspace".to_owned()
    } else {
        sb.folders()[0].clone()
    };
    assert_eq!(rt.state.local_name(), Some(sb.name.as_str()));
    assert_eq!(text_of(rt, "detail-name"), Some(sb.name.clone()));
    assert_eq!(text_of(rt, "detail-workspace/value"), Some(workspaces));
    let agent = Agent::from_id(&sb.agent).map_or(sb.agent.clone(), |a| a.label().to_owned());
    assert_eq!(text_of(rt, "detail-agent/value"), Some(agent));
}

fn drag_divider(rt: &mut Runtime<State>, dx: f32) {
    let (x, y) = rt.find("sidebar-grip").unwrap();
    rt.pointer_down(x, y);
    for i in 1..=10 {
        rt.pointer_move(x + dx * i as f32 / 10.0, y);
        rt.frame(1.0 / 60.0);
    }
    rt.pointer_up(x + dx, y);
    settle(rt);
}

/// The detail card floats `INSET` points in from the window's top, right and bottom edges,
/// and starts where the sidebar ends.
fn assert_layout(rt: &Runtime<State>, (w, h): (f32, f32)) {
    let sidebar_w = rt.state.sidebar.width();
    let [x, y, cw, ch] = rect(rt, "main-pane");
    assert!(
        (x - sidebar_w).abs() < 0.5,
        "card starts at the sidebar's edge: {x} vs {sidebar_w}"
    );
    assert_eq!(y, INSET, "card is inset from the top");
    assert_eq!(x + cw, w - INSET, "card is inset from the right");
    assert_eq!(y + ch, h - INSET, "card is inset from the bottom");
    assert!(cw > 0.0, "card is visible in a {w}×{h} window");
}

/// Brings the window to the front, as switching back to Pail does.
fn focus_window(rt: &mut Runtime<State>) {
    rt.window_focus(false);
    rt.window_focus(true);
}

/// Lists again, as ⌘R (View ▸ Refresh) does, and waits for the answer.
fn refresh_and_wait(rt: &mut Runtime<State>, done: impl Fn(&State) -> bool) {
    rt.update(|s, _| refresh(s));
    wait_until(rt, done);
}

/// The window's clock, which the headless runtime steps virtually.
fn clock(rt: &mut Runtime<State>) -> f64 {
    let mut now = 0.0;
    rt.update(|_, tx| now = tx.clock());
    now
}

/// Runs frames until the clock reaches `until`, letting background answers land as it goes.
fn step_to(rt: &mut Runtime<State>, until: f64) {
    while clock(rt) < until {
        rt.frame(0.05);
        std::thread::sleep(Duration::from_millis(1));
    }
}

fn status_of(s: &State, name: &str) -> Option<String> {
    s.inventory
        .sandboxes()
        .iter()
        .find(|r| r.name == name)
        .map(|r| r.status.clone())
}

/// Clicks New Sandbox: the form opens on its own, with no folder picker yet.
fn open_new_sandbox(rt: &mut Runtime<State>) {
    click(rt, "new-sandbox-button");
    assert!(rt.state.draft().is_some(), "the form opens straight away");
    assert!(rt.file_dialog().is_none(), "no folder picker until Choose…");
}

/// Clicks Choose… and answers the folder picker with `folder`, or cancels it.
fn choose_in(rt: &mut Runtime<State>, folder: Option<&str>) {
    click(rt, "new-choose");
    let (kind, _) = rt.file_dialog().expect("the folder picker is open");
    assert_eq!(kind, rune::FileDialogKind::Folder);
    rt.resolve_file_dialog(folder.map(PathBuf::from)).unwrap();
    settle(rt);
}

/// A sandbox `sbx create` made on `folder`, as `sbx ls` would then list it.
fn made(name: &str, folder: &Path) -> Sandbox {
    Sandbox {
        name: name.into(),
        status: "running".into(),
        agent: Agent::Codex.id().into(),
        workspaces: vec![folder.display().to_string()],
        ..Sandbox::default()
    }
}

/// Return in the name field runs the same action as the Create button.
fn create_from_menu_or_return(s: &mut State, tx: &mut Tx) {
    create(s, tx)
}

/// A fresh folder for Open in Terminal's scripts, named for `test`, with a space in it.
fn scripts_dir(rt: &mut Runtime<State>, test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("pail test {}-{test}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    rt.update(|s, _| s.scripts = dir.clone());
    dir
}

/// Runs frames until Open in Terminal's background write has asked macOS to open something,
/// or failed, and returns what it asked to open.
fn opened_paths(rt: &mut Runtime<State>) -> Vec<PathBuf> {
    let start = std::time::Instant::now();
    let mut paths = Vec::new();
    while paths.is_empty()
        && rt.state.open_failed.is_none()
        && start.elapsed() < Duration::from_secs(2)
    {
        std::thread::sleep(Duration::from_millis(2));
        rt.frame(1.0 / 60.0);
        paths.extend(rt.take_path_requests().into_iter().map(|r| {
            assert_eq!(r.action, rune::PathAction::Open);
            r.path
        }));
    }
    settle(rt);
    paths.extend(rt.take_path_requests().into_iter().map(|r| r.path));
    paths
}

/// The samples, with `stopped` listed as stopped.
fn samples_with_stopped(stopped: &[String]) -> Vec<Sandbox> {
    samples()
        .into_iter()
        .map(|sb| {
            if stopped.contains(&sb.name) {
                Sandbox {
                    status: "stopped".into(),
                    ..sb
                }
            } else {
                sb
            }
        })
        .collect()
}

/// The samples, with `running` listed as running.
fn samples_with_running(running: &[&str]) -> Vec<Sandbox> {
    samples()
        .into_iter()
        .map(|sb| {
            if running.contains(&sb.name.as_str()) {
                Sandbox {
                    status: "running".into(),
                    ..sb
                }
            } else {
                sb
            }
        })
        .collect()
}

/// Opens Remove's confirmation for `name`, which the samples list as stopped.
fn ask_to_remove(rt: &mut Runtime<State>, name: &str) {
    click(rt, name);
    click(rt, "detail-remove");
    assert_eq!(rt.state.removal().map(|r| r.name.as_str()), Some(name));
    assert_eq!(text_of(rt, "remove-title").as_deref(), Some(name));
}

/// Picks `label` in Settings' Open sessions in control.
fn choose_open_in(rt: &mut Runtime<State>, label: &str) {
    let [x, y, w, h] = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.path.contains("/settings-open-in/")
                && e.role == "radio"
                && e.label.as_deref() == Some(label)
        })
        .unwrap_or_else(|| panic!("no {label} choice"))
        .rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    settle(rt);
}

/// Opens Settings once sbx has said how the accounts are stored.
fn open_settings_checked(rt: &mut Runtime<State>) {
    wait_until(rt, |s| s.accounts != Accounts::Checking);
    click(rt, "settings-button");
    click(rt, "settings-nav-accounts");
    assert_eq!(text_of(rt, "settings-crumb").as_deref(), Some("Accounts"));
    wait_until(rt, |s| {
        s.accounts != Accounts::Checking && s.account_busy.is_none()
    });
}

/// `service`'s account, as Pail last heard it.
fn account(s: &State, service: Service) -> Account {
    s.accounts.get(service)
}

/// Presses `label`'s card on Settings' Appearance page.
fn click_scheme(rt: &mut Runtime<State>, label: &str) {
    let [x, y, w, h] = rt
        .elements()
        .into_iter()
        .find(|e| {
            e.path.contains("/settings-schemes/")
                && e.role == "radio"
                && e.label.as_deref() == Some(label)
        })
        .unwrap_or_else(|| panic!("no {label} card"))
        .rect;
    rt.pointer_down(x + w / 2.0, y + h / 2.0);
    rt.pointer_up(x + w / 2.0, y + h / 2.0);
    settle(rt);
}
