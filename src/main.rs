//! Pail, step 3: hardcoded sandbox rows, one per status, in a resizable sidebar beside a floating
//! detail card.

#![forbid(unsafe_code)]

use rune::{AppSpec, Chrome, Cx, El, el, row, text};
use rune_kit::{Kit, Loader};
use rune_kit::shell::{PaneState, Sidebar, SidebarRow, SplitView};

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

/// Stand-ins until Pail reads sandboxes from Docker, as `(name, status)` with the status spelled
/// as `sbx ls --json` reports it. The first name is long enough to overflow the sidebar.
const SAMPLES: &[(&str, &str)] = &[
    ("codex-docker-sandboxes-desktop-manager-experiment", "running"),
    ("codex-pail", "stopped"),
    ("codex-api-server", "creating"),
    ("codex-website", "starting"),
    ("codex-docs", "stopping"),
    ("codex-data-pipeline", "failed"),
    ("codex-scratch", "paused"),
];

/// How a status reads at a glance. Docker documents only `running` and `stopped`; the in-between
/// states and `failed` are names the CLI uses that a sandbox may pass through.
#[derive(Debug, PartialEq)]
enum Tone {
    Running,
    Busy,
    Failed,
    Idle,
}

fn tone(status: &str) -> Tone {
    match status {
        "running" => Tone::Running,
        "creating" | "starting" | "stopping" | "removing" => Tone::Busy,
        "failed" | "error" => Tone::Failed,
        // `stopped`, and anything unrecognised, so a new status still shows quietly.
        _ => Tone::Idle,
    }
}

/// `running` reads as "Running".
fn status_label(status: &str) -> String {
    let mut chars = status.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

struct State {
    /// Kept in points, so resizing the window leaves the sidebar's width alone.
    sidebar: PaneState,
}

fn init() -> State {
    State { sidebar: PaneState::new(SIDEBAR_DEFAULT).range(SIDEBAR_MIN, SIDEBAR_MAX) }
}

/// A sandbox's status as a mark and a label: a green dot while running, an amber turning ring
/// while it changes state, a red dot when it failed, and a grey dot otherwise.
fn status(status: &str, k: &Kit) -> El {
    let dot = |color| el().size(6.0, 6.0).radius(3.0).fill(color);
    let (mark, ink) = match tone(status) {
        Tone::Running => (dot(k.c.success.icon), k.c.success.fg),
        Tone::Busy => (Loader::new().size(10.0).color(k.c.warning.icon).build(k), k.c.warning.fg),
        Tone::Failed => (dot(k.c.danger.icon), k.c.danger.fg),
        Tone::Idle => (dot(k.c.text_faint), k.c.text_faint),
    };
    row().key("sandbox-status").gap(5.0).center_y()
        .child(row().size(10.0, 10.0).center().child(mark))
        .child(text(status_label(status)).font(k.ty.small).color(ink))
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let k = Kit::neutral(cx.system_dark());
    let sidebar = SAMPLES.iter().fold(Sidebar::new().label("Sandboxes"), |list, &(name, state)| {
        list.child(SidebarRow::new(name).trailing(status(state, &k)).build(&k).key(name))
    });
    let sidebar = sidebar.build(&k);
    SplitView::new(el().key("detail").w_full().h_full())
        .sidebar(&s.sidebar, |s: &mut State| &mut s.sidebar, sidebar)
        .titlebar_inset(cx.titlebar_inset())
        .frame_inset(INSET)
        .toolbar_in_panel()
        .build(&k)
}

fn main() {
    // Content runs under the title bar; the traffic lights sit in the sidebar's top-left corner.
    let chrome = Chrome { full_size_content: true, traffic_lights: Some((16.0, 25.0)), drag_regions: true };
    let spec = AppSpec { min_size: Some(MIN_WINDOW), ..AppSpec::new("Pail", (900.0, 600.0), init, view) };
    rune::App::new(spec).chrome(chrome).run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    const LONG_NAME: &str = SAMPLES[0].0;

    fn runtime(size: (f32, f32)) -> Runtime<State> {
        let mut rt = Runtime::new(init(), view, size, Env { system_dark: true, scale: 2.0 });
        settle(&mut rt);
        rt
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..90 { rt.frame(1.0 / 60.0); }
    }

    fn resize(rt: &mut Runtime<State>, size: (f32, f32)) {
        rt.set_viewport(size, 2.0);
        settle(rt);
    }

    fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] { rt.presented(key).unwrap().0 }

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
    fn statuses_read_as_running_changing_failed_or_idle() {
        assert_eq!(tone("running"), Tone::Running);
        for s in ["creating", "starting", "stopping", "removing"] { assert_eq!(tone(s), Tone::Busy, "{s}"); }
        assert_eq!(tone("failed"), Tone::Failed);
        for s in ["stopped", "paused", "", "something-new"] { assert_eq!(tone(s), Tone::Idle, "{s}"); }
        assert_eq!(status_label("running"), "Running");
        assert_eq!(status_label(""), "");
    }

    #[test]
    fn every_sample_shows_its_whole_status() {
        let mut rt = runtime((900.0, 600.0));
        drag_divider(&mut rt, -(SIDEBAR_DEFAULT - SIDEBAR_MIN));
        for (name, _) in SAMPLES {
            let [x, _, w, _] = rect(&rt, &format!("{name}/sandbox-status"));
            assert!(x + w <= SIDEBAR_MIN, "{name}'s status fits a {SIDEBAR_MIN}-point sidebar");
        }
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
}
