//! Pail, step 2: an empty sidebar beside an empty detail pane that floats as a rounded card.

#![forbid(unsafe_code)]

use rune::{AppSpec, Chrome, Cx, El, el};
use rune_kit::Kit;
use rune_kit::shell::{PaneState, SplitView};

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
}

fn init() -> State {
    State { sidebar: PaneState::new(SIDEBAR_DEFAULT).range(SIDEBAR_MIN, SIDEBAR_MAX) }
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let k = Kit::neutral(cx.system_dark());
    SplitView::new(el().key("detail").w_full().h_full())
        .sidebar(&s.sidebar, |s: &mut State| &mut s.sidebar, el().key("sidebar").w_full().h_full())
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
