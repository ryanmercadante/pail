//! Pail, step 1: one empty panel that fills a resizable window.

#![forbid(unsafe_code)]

use rune::tok;
use rune::{AppSpec, Cx, El, el};

#[derive(Default)]
struct State;

fn view(_: &State, _: &mut Cx<State>) -> El {
    el().key("panel").w_full().h_full().fill(tok::theme(true).bg)
}

fn main() {
    rune::run(AppSpec::new("Pail", (900.0, 600.0), State::default, view));
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn the_panel_fills_the_window_as_it_resizes() {
        let env = Env { system_dark: true, scale: 2.0 };
        let mut rt = Runtime::new(State, view, (900.0, 600.0), env);
        // Larger, then down to the default minimum window (420×400), then wide and short.
        for (w, h) in [(900.0, 600.0), (1600.0, 1000.0), (420.0, 400.0), (1200.0, 400.0)] {
            rt.set_viewport((w, h), 2.0);
            rt.frame(1.0 / 60.0);
            let (rect, _) = rt.presented("panel").expect("panel is presented");
            assert_eq!(rect, [0.0, 0.0, w, h], "panel fills a {w}×{h} window");
        }
    }
}
