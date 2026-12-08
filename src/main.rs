//! Pail, step 5: finds Docker's `sbx` CLI in the background and asks for its version, with
//! install steps and Retry when it's missing. Once it answers, hardcoded sandbox rows fill the
//! resizable sidebar, and selecting one shows its details in the floating card beside it.

#![forbid(unsafe_code)]

mod detail;
mod sandbox;
mod sbx;
mod setup;
mod status;

use rune::{AppHandle, AppSpec, Chrome, Cx, El, Key, KeyEvent, Mods, Tx, text};
use rune_kit::Kit;
use rune_kit::shell::{PaneState, Sidebar, SidebarRow, SplitView};

use sandbox::Sandbox;
use sbx::Cli;

const SIDEBAR_DEFAULT: f32 = 240.0;
const SIDEBAR_MIN: f32 = 160.0;
const SIDEBAR_MAX: f32 = 420.0;
/// The detail card never gets narrower than this.
const DETAIL_MIN: f32 = 240.0;
/// Window background showing around the detail card.
const INSET: f32 = 8.0;
/// Rune's shell doesn't squeeze the sidebar for a narrow window, so the window itself can't get
/// narrower than the widest sidebar plus the narrowest card.
const MIN_WINDOW: (f32, f32) = (SIDEBAR_MAX + DETAIL_MIN + INSET, 400.0);

struct State {
    /// Kept in points, so resizing the window leaves the sidebar's width alone.
    sidebar: PaneState,
    /// By name, so a selection can outlive a refresh of the list.
    selected: Option<String>,
    cli: Cli,
    /// Finds and asks the CLI, off the UI thread: `sbx::check`, or a stand-in in tests.
    check: fn() -> Cli,
    /// Brings the check's answer back to the UI thread.
    handle: AppHandle<State>,
}

/// The sandboxes to list: none until the CLI answers.
fn rows(s: &State) -> &'static [Sandbox] {
    match s.cli {
        Cli::Ready { .. } => sandbox::SAMPLES,
        _ => &[],
    }
}

/// Looks for the CLI again on a task thread, showing Checking until it answers.
fn start_check(s: &mut State) {
    s.cli = Cli::Checking;
    let (check, handle) = (s.check, s.handle.clone());
    let spawned = rune::task::spawn("sbx version", move || {
        let cli = check();
        handle.update(move |s, _| s.cli = cli);
    });
    if let Err(e) = spawned {
        s.cli = Cli::Failed { message: format!("Couldn't start a background task: {e}") };
    }
}

/// Moves the selection `by` rows, stopping at the ends, or selects the first row when none is.
/// False when there are no rows to move through.
fn step_selection(s: &mut State, by: isize) -> bool {
    let rows = rows(s);
    if rows.is_empty() { return false }
    let at = s.selected.as_deref().and_then(|name| rows.iter().position(|r| r.name == name));
    let next = match at {
        Some(i) => i.saturating_add_signed(by).min(rows.len().saturating_sub(1)),
        None => 0,
    };
    s.selected = rows.get(next).map(|r| r.name.to_owned());
    true
}

/// While the list has focus it moves the selection itself; this covers the arrows before
/// anything has focus, such as right after launch.
fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if tx.focused().is_some() || ev.mods != Mods::default() { return false }
    match ev.key {
        Key::Up => step_selection(s, -1),
        Key::Down => step_selection(s, 1),
        _ => false,
    }
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let k = Kit::neutral(cx.system_dark());
    let mut sidebar = rows(s).iter().fold(Sidebar::new().label("Sandboxes"), |list, sb| {
        let name = sb.name;
        let row = SidebarRow::new(name)
            .trailing(status::badge(sb.status, &k))
            .selected(s.selected.as_deref() == Some(name))
            .on_select(move |s: &mut State, _: &mut Tx| s.selected = Some(name.to_owned()));
        list.child(row.build(&k).key(name))
    });
    let card = match &s.cli {
        Cli::Ready { version, .. } => {
            sidebar = sidebar.footer(text(format!("sbx {version}")).key("cli-version").font(k.ty.small).color(k.c.text_faint));
            detail::view(s.selected.as_deref().and_then(sandbox::find), &k)
        }
        cli => setup::view(cli, &k, |s: &mut State, _: &mut Tx| start_check(s)),
    };
    SplitView::new(card)
        .sidebar(&s.sidebar, |s: &mut State| &mut s.sidebar, sidebar.build(&k))
        .titlebar_inset(cx.titlebar_inset())
        .frame_inset(INSET)
        .toolbar_in_panel()
        .build(&k)
}

/// The whole app, shared by `main` and the headless tests so both run the same spec.
fn app() -> rune::App<State> {
    app_with(sbx::check)
}

/// The app with `check` standing in for finding and asking the CLI.
fn app_with(check: fn() -> Cli) -> rune::App<State> {
    let spec = AppSpec {
        min_size: Some(MIN_WINDOW),
        on_key: Some(on_key),
        // Starting states for headless snapshots: `cargo run -- --snap out.png --scene empty`.
        scenes: &[
            ("ready", |s| s.cli = sample_ready()),
            ("empty", |s| { s.cli = sample_ready(); s.selected = None }),
            ("no-workspace", |s| { s.cli = sample_ready(); s.selected = Some("shell-scratch".into()) }),
            ("cli-missing", |s| s.cli = Cli::Missing),
            ("cli-failed", |s| s.cli = Cli::Failed { message: "error: sandboxd is not running\nRun `sbx daemon start` and try again.".into() }),
        ],
        // `App::init` below builds the state, since it needs the app's handle.
        ..AppSpec::new("Pail", (900.0, 600.0), || unreachable!("App::init builds the state"), view)
    };
    // Content runs under the title bar; the traffic lights sit in the sidebar's top-left corner.
    let chrome = Chrome { full_size_content: true, traffic_lights: Some((16.0, 25.0)), drag_regions: true };
    let app = rune::App::new(spec).chrome(chrome);
    let (handle, ready) = (app.handle(), app.handle());
    app.init(move || State {
        sidebar: PaneState::new(SIDEBAR_DEFAULT).range(SIDEBAR_MIN, SIDEBAR_MAX),
        selected: sandbox::SAMPLES.first().map(|s| s.name.to_owned()),
        cli: Cli::Checking,
        check,
        handle,
    })
    // The first check starts once the window is up, so launch never waits on it.
    .on_ready(move |_| ready.update(|s, _| start_check(s)))
}

/// A CLI that answered, for snapshots and tests.
fn sample_ready() -> Cli {
    Cli::Ready { path: "/opt/homebrew/bin/sbx".into(), version: "v0.55.0".into() }
}

fn main() {
    app().run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Mutex, OnceLock};
    use std::thread::ThreadId;
    use std::time::Duration;

    const LONG_NAME: &str = sandbox::SAMPLES[0].name;

    /// The app once the CLI has answered, through the same background check as a launch.
    fn runtime(size: (f32, f32)) -> Runtime<State> {
        let mut rt = launch(size, sample_ready);
        wait_for(&mut rt, |cli| matches!(cli, Cli::Ready { .. }));
        rt
    }

    /// The app just launched, with `check` standing in for the CLI.
    fn launch(size: (f32, f32), check: fn() -> Cli) -> Runtime<State> {
        let mut rt = app_with(check).headless_runtime_with_on_ready(size, Env { system_dark: true, scale: 2.0 });
        rt.frame(0.0);
        rt
    }

    /// Runs frames until the background check's answer satisfies `done`.
    fn wait_for(rt: &mut Runtime<State>, done: impl Fn(&Cli) -> bool) {
        let start = std::time::Instant::now();
        while !done(&rt.state.cli) {
            assert!(start.elapsed() < Duration::from_secs(5), "still {:?}", rt.state.cli);
            std::thread::sleep(Duration::from_millis(2));
            rt.frame(1.0 / 60.0);
        }
        settle(rt);
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..90 { rt.frame(1.0 / 60.0); }
    }

    fn resize(rt: &mut Runtime<State>, size: (f32, f32)) {
        rt.set_viewport(size, 2.0);
        settle(rt);
    }

    fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] { rt.presented(key).unwrap().0 }

    /// The text drawn by the element whose path ends with `path`.
    fn text_of(rt: &Runtime<State>, path: &str) -> Option<String> {
        rt.elements().into_iter().find(|e| e.path.ends_with(&format!("/{path}")) || e.path == path).and_then(|e| e.text)
    }

    fn press(rt: &mut Runtime<State>, key: Key) {
        rt.key(KeyEvent { key, mods: Mods::default() });
        settle(rt);
    }

    fn click(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }

    /// The card shows `sb`'s name, workspace and agent.
    fn assert_shows(rt: &Runtime<State>, sb: &sandbox::Sandbox) {
        assert_eq!(rt.state.selected.as_deref(), Some(sb.name));
        assert_eq!(text_of(rt, "detail-name").as_deref(), Some(sb.name));
        assert_eq!(text_of(rt, "detail-workspace/value").as_deref(), Some(sb.workspace.unwrap_or("None")));
        assert_eq!(text_of(rt, "detail-agent/value").as_deref(), Some(sb.agent));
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
        assert!((x - sidebar_w).abs() < 0.5, "card starts at the sidebar's edge: {x} vs {sidebar_w}");
        assert_eq!(y, INSET, "card is inset from the top");
        assert_eq!(x + cw, w - INSET, "card is inset from the right");
        assert_eq!(y + ch, h - INSET, "card is inset from the bottom");
        assert!(cw > 0.0, "card is visible in a {w}×{h} window");
    }

    #[test]
    fn dragging_the_divider_resizes_the_sidebar_without_resizing_the_window() {
        let mut rt = runtime((900.0, 600.0));
        assert_eq!(rt.state.sidebar.width(), SIDEBAR_DEFAULT);
        assert_layout(&rt, (900.0, 600.0));

        drag_divider(&mut rt, 60.0);
        assert_eq!(rt.state.sidebar.width(), SIDEBAR_DEFAULT + 60.0);
        assert_layout(&rt, (900.0, 600.0));

        drag_divider(&mut rt, -60.0);
        assert_eq!(rt.state.sidebar.width(), SIDEBAR_DEFAULT);
        drag_divider(&mut rt, 1000.0);
        assert_eq!(rt.state.sidebar.width(), SIDEBAR_MAX, "stops at the sidebar's maximum");
        assert_layout(&rt, (900.0, 600.0));
    }

    #[test]
    fn resizing_the_window_keeps_the_sidebar_width() {
        let mut rt = runtime((900.0, 600.0));
        for size in [(1600.0, 1000.0), (700.0, 500.0), MIN_WINDOW] {
            resize(&mut rt, size);
            assert_eq!(rt.state.sidebar.width(), SIDEBAR_DEFAULT);
            assert_layout(&rt, size);
        }
    }

    #[test]
    fn both_panes_fit_at_the_minimum_window_size() {
        let mut rt = runtime(MIN_WINDOW);
        drag_divider(&mut rt, 1000.0);
        assert_layout(&rt, MIN_WINDOW);
        assert_eq!(rect(&rt, "main-pane")[2], DETAIL_MIN, "the card keeps its minimum width");
        drag_divider(&mut rt, -60.0);
        assert_layout(&rt, MIN_WINDOW);
    }

    #[test]
    fn a_long_sandbox_name_truncates_while_its_status_stays_whole() {
        let mut rt = runtime((900.0, 600.0));
        drag_divider(&mut rt, 1000.0);
        let status_wide = rect(&rt, &format!("{LONG_NAME}/sandbox-status"));
        let name_wide = rect(&rt, &format!("{LONG_NAME}/label"));
        drag_divider(&mut rt, -(SIDEBAR_MAX - SIDEBAR_MIN));
        assert_eq!(rt.state.sidebar.width(), SIDEBAR_MIN);

        for (sidebar_max, name, status) in [(SIDEBAR_MAX, name_wide, status_wide), (SIDEBAR_MIN, rect(&rt, &format!("{LONG_NAME}/label")), rect(&rt, &format!("{LONG_NAME}/sandbox-status")))] {
            assert!(name[0] + name[2] <= status[0], "the name ends before the status starts");
            assert!(status[0] + status[2] <= sidebar_max, "the status is inside a {sidebar_max}-point sidebar");
        }
        assert_eq!(rect(&rt, &format!("{LONG_NAME}/sandbox-status"))[2], status_wide[2], "the status keeps its full width");
        assert!(rect(&rt, &format!("{LONG_NAME}/label"))[2] < name_wide[2], "the name gives up the space");
    }

    #[test]
    fn every_sample_shows_its_whole_status() {
        let mut rt = runtime((900.0, 600.0));
        drag_divider(&mut rt, 1000.0);
        let status = |rt: &Runtime<State>, name: &str| rect(rt, &format!("{name}/sandbox-status"));
        let wide: Vec<[f32; 4]> = sandbox::SAMPLES.iter().map(|sb| status(&rt, sb.name)).collect();
        drag_divider(&mut rt, -(SIDEBAR_MAX - SIDEBAR_MIN));
        assert_eq!(rt.state.sidebar.width(), SIDEBAR_MIN);
        for (sb, wide) in sandbox::SAMPLES.iter().zip(wide) {
            let [x, _, w, _] = status(&rt, sb.name);
            assert!(x + w <= SIDEBAR_MIN, "{}'s status fits a {SIDEBAR_MIN}-point sidebar", sb.name);
            assert_eq!(w, wide[2], "{}'s status keeps its full width", sb.name);
        }
    }

    #[test]
    fn the_first_sandbox_starts_selected() {
        let rt = runtime((900.0, 600.0));
        assert_shows(&rt, &sandbox::SAMPLES[0]);
    }

    #[test]
    fn clicking_a_row_shows_its_sandbox() {
        let mut rt = runtime((900.0, 600.0));
        for sb in [&sandbox::SAMPLES[3], &sandbox::SAMPLES[6], &sandbox::SAMPLES[1]] {
            click(&mut rt, sb.name);
            assert_shows(&rt, sb);
        }
    }

    #[test]
    fn arrow_keys_step_through_the_rows_before_anything_has_focus() {
        let mut rt = runtime((900.0, 600.0));
        press(&mut rt, Key::Down);
        assert_shows(&rt, &sandbox::SAMPLES[1]);
        press(&mut rt, Key::Up);
        press(&mut rt, Key::Up);
        assert_shows(&rt, &sandbox::SAMPLES[0]);
        for _ in 0..20 { press(&mut rt, Key::Down); }
        assert_shows(&rt, sandbox::SAMPLES.last().unwrap());
    }

    #[test]
    fn arrow_keys_step_through_the_rows_after_a_click() {
        let mut rt = runtime((900.0, 600.0));
        click(&mut rt, sandbox::SAMPLES[2].name);
        press(&mut rt, Key::Down);
        assert_shows(&rt, &sandbox::SAMPLES[3]);
        press(&mut rt, Key::Up);
        press(&mut rt, Key::Up);
        assert_shows(&rt, &sandbox::SAMPLES[1]);
    }

    #[test]
    fn with_nothing_selected_the_card_says_so_and_down_selects_the_first_row() {
        let mut rt = runtime((900.0, 600.0));
        rt.update(|s, _| s.selected = None);
        settle(&mut rt);
        assert_eq!(text_of(&rt, "detail-empty").as_deref(), Some("No sandbox selected"));
        press(&mut rt, Key::Down);
        assert_shows(&rt, &sandbox::SAMPLES[0]);
    }

    #[test]
    fn a_sidebar_dragged_shut_comes_back_from_the_toggle_button() {
        let mut rt = runtime((900.0, 600.0));
        drag_divider(&mut rt, -1000.0);
        assert!(!rt.state.sidebar.is_open(), "dragging well past the minimum closes the sidebar");

        let (x, y) = rt.find("sidebar-toggle").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert!(rt.state.sidebar.is_open());
        assert_eq!(rt.state.sidebar.width(), SIDEBAR_MIN, "it reopens at the narrowest width it was dragged to");
        assert_layout(&rt, (900.0, 600.0));
    }

    #[test]
    fn the_check_runs_off_the_ui_thread_and_the_rows_appear_when_the_cli_answers() {
        static CHECKED_ON: OnceLock<ThreadId> = OnceLock::new();
        static GO: Mutex<()> = Mutex::new(());
        fn held_check() -> Cli {
            CHECKED_ON.set(std::thread::current().id()).unwrap();
            let _go = GO.lock().unwrap();
            sample_ready()
        }

        // Hold the check until the UI has shown that it's waiting.
        let hold = GO.lock().unwrap();
        let mut rt = launch((900.0, 600.0), held_check);
        settle(&mut rt);
        assert_eq!(rt.state.cli, Cli::Checking);
        assert_eq!(text_of(&rt, "setup-title").as_deref(), Some("Looking for Docker Sandboxes…"));
        assert!(rt.find(LONG_NAME).is_none(), "no rows before the CLI answers");
        press(&mut rt, Key::Down);
        assert_eq!(rt.state.selected.as_deref(), Some(LONG_NAME), "arrows leave the selection alone while there are no rows");

        drop(hold);
        wait_for(&mut rt, |cli| matches!(cli, Cli::Ready { .. }));
        assert_ne!(CHECKED_ON.get(), Some(&std::thread::current().id()), "the check ran on another thread");
        assert_shows(&rt, &sandbox::SAMPLES[0]);
        assert_eq!(text_of(&rt, "cli-version").as_deref(), Some("sbx v0.55.0"));
    }

    #[test]
    fn a_missing_cli_shows_how_to_install_it_and_retry_finds_it() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn installed_after_first_look() -> Cli {
            if CALLS.fetch_add(1, Ordering::SeqCst) == 0 { Cli::Missing } else { sample_ready() }
        }

        let mut rt = launch((900.0, 600.0), installed_after_first_look);
        wait_for(&mut rt, |cli| *cli == Cli::Missing);
        assert_eq!(text_of(&rt, "setup-title").as_deref(), Some("Docker Sandboxes isn't installed"));
        assert_eq!(text_of(&rt, "setup-install").as_deref(), Some(sbx::INSTALL_COMMANDS));
        assert!(rt.find("setup-docs").is_some(), "links to the install guide");
        assert!(rt.find(LONG_NAME).is_none(), "no rows without the CLI");

        click(&mut rt, "setup-retry");
        wait_for(&mut rt, |cli| matches!(cli, Cli::Ready { .. }));
        assert_eq!(CALLS.load(Ordering::SeqCst), 2);
        assert_shows(&rt, &sandbox::SAMPLES[0]);
    }

    #[test]
    fn a_failing_cli_shows_what_it_said_and_retry_asks_again() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn broken() -> Cli {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Cli::Failed { message: "error: sandboxd is not running".into() }
        }

        let mut rt = launch((900.0, 600.0), broken);
        wait_for(&mut rt, |cli| matches!(cli, Cli::Failed { .. }));
        assert_eq!(text_of(&rt, "setup-title").as_deref(), Some("Docker Sandboxes didn't respond"));
        assert_eq!(text_of(&rt, "setup-error").as_deref(), Some("error: sandboxd is not running"));

        click(&mut rt, "setup-retry");
        wait_for(&mut rt, |_| CALLS.load(Ordering::SeqCst) == 2);
        wait_for(&mut rt, |cli| matches!(cli, Cli::Failed { .. }));
        assert!(rt.find("setup-retry").is_some(), "Retry stays for another try");
    }

    #[test]
    fn a_long_error_scrolls_and_leaves_retry_in_the_card() {
        fn wordy() -> Cli {
            let line = "error: something went wrong in a way that takes a long sentence to explain properly";
            Cli::Failed { message: [line; 12].join("\n") }
        }
        let mut rt = launch(MIN_WINDOW, wordy);
        wait_for(&mut rt, |cli| matches!(cli, Cli::Failed { .. }));
        drag_divider(&mut rt, 1000.0);
        let [_, card_y, _, card_h] = rect(&rt, "main-pane");
        let [_, y, _, h] = rect(&rt, "setup-retry");
        assert!(y + h <= card_y + card_h, "Retry ends at {} inside a card ending at {}", y + h, card_y + card_h);
    }
}
