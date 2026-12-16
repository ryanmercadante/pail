//! Shared Harbor colors, artwork and controls. Keep the same Rune kit for every window layer.

use std::sync::OnceLock;

use rune::{Color, El, Icon, ImageFilter, Pixels, TextStyle, el, icon, row, text};
use rune_kit::{ButtonMetrics, DialogMetrics, Kit, PaletteFocus, PaletteSeed};

fn color(value: &str) -> Color {
    rune::color::hex(value).expect("Harbor color")
}

pub fn kit(dark: bool) -> Kit {
    let pick = |day, night| color(if dark { night } else { day });
    let paper = pick("#fffefa", "#1c2223");
    let ink = pick("#242723", "#edf2ed");
    let accent = pick("#1e5951", "#99debe");
    let mut k = Kit::from_palette_focus(
        PaletteSeed {
            bg: paper,
            fg: ink,
            accent,
        },
        PaletteFocus::Accent,
    );
    let c = &mut k.c;
    c.bg_base = paper;
    c.bg_deep = pick("#f4f3ed", "#161b1c");
    c.layer_01 = pick("#f6f5ef", "#252d2d");
    c.bg_button_neutral = pick("#ffffff", "#252d2d");
    c.text_base = ink;
    c.text_muted = pick("#59645d", "#bac7c4");
    c.text_faint = pick("#646a63", "#a2b0ad");
    c.icon_muted = c.text_muted;
    c.icon_faint = c.text_faint;
    c.bg_icon_button_contrast = accent;
    c.bg_contrast = accent;
    c.text_contrast = pick("#ffffff", "#112d23");
    c.submit_fg = c.text_contrast;
    c.submit_icon = c.text_contrast;
    c.submit_highlight = Color::TRANSPARENT;
    c.border_muted = pick("#e3e3dc", "#36403f");
    c.border_base = pick("#ddded6", "#414b4a");
    c.pressed = pick("#dce9e0", "#243e37");
    c.hover = ink.alpha(0.06);
    c.scrim = color("#0e1e1d").alpha(if dark { 0.56 } else { 0.38 });
    c.success.fg = pick("#18664f", "#86dbae");
    c.success.icon = pick("#34a478", "#5acf93");
    c.warning.fg = pick("#8b4a15", "#ffc795");
    c.warning.bg = pick("#fff3df", "#3e3026");
    c.danger.fg = pick("#ad362a", "#ff9f92");
    k.radius.md = 8.0;
    k.radius.lg = 13.0;
    k.ty.small.size = 12.0;
    k.ty.small_medium.size = 12.0;
    k.ty.ui.size = 14.0;
    k.ty.ui_medium.size = 14.0;
    k.ty.mono.size = 13.0;
    k.ty.small = k.ty.small.lh(16.0);
    k.ty.small_medium = k.ty.small_medium.lh(16.0);
    k.ty.ui = k.ty.ui.lh(19.0);
    k.ty.ui_medium = k.ty.ui_medium.lh(19.0);
    k.ty.mono = k.ty.mono.lh(18.0);
    let mut buttons = ButtonMetrics::kit(&k);
    buttons.regular.height = 30.0;
    buttons.large.height = 36.0;
    buttons.large.radius = 9.0;
    k.metrics.button = Some(buttons);
    k.metrics.dialog = Some(DialogMetrics {
        radius: 14.0,
        padding: 18.0,
        title: Some(heading(&k, 19.0)),
    });
    k
}

pub fn heading(k: &Kit, size: f32) -> TextStyle {
    TextStyle {
        size,
        ..k.ty.ui_medium
    }
    .lh(size + 5.0)
}

// The three sprites are tiny and immutable. Reuse the same texture across frames and dialogs.
fn sprite(cache: &'static OnceLock<Pixels>, bytes: &'static [u8]) -> El {
    let pixels = cache.get_or_init(|| {
        let (w, h, rgba) = rune::image::png_rgba_bytes(bytes).expect("embedded Harbor PNG");
        Pixels::from_rgba(w, h, rgba)
    });
    el().pixels(pixels)
        .image_filter(ImageFilter::Nearest)
        .a11y_hidden()
}

pub fn logo() -> El {
    static PAIL: OnceLock<Pixels> = OnceLock::new();
    sprite(&PAIL, include_bytes!("../../assets/harbor/pail.png")).size(24.0, 23.0)
}

pub fn coast(dark: bool) -> El {
    static DAY: OnceLock<Pixels> = OnceLock::new();
    static NIGHT: OnceLock<Pixels> = OnceLock::new();
    if dark {
        sprite(&NIGHT, include_bytes!("../../assets/harbor/night.png"))
    } else {
        sprite(&DAY, include_bytes!("../../assets/harbor/day.png"))
    }
}

pub fn banner(k: &Kit, illustrated: bool) -> El {
    let bg = color(if k.dark { "#222e30" } else { "#eff4eb" });
    let frame = rune::col()
        .w_full()
        .radius(13.0)
        .clip_rounded(13.0)
        .fill(bg);
    if !illustrated {
        return frame;
    }
    frame
        .child(
            coast(k.dark)
                .pin(None, Some(0.0), Some(0.0), Some(0.0))
                .w(362.0),
        )
        .child(
            el().pin(None, Some(0.0), Some(0.0), Some(0.0))
                .w(362.0)
                .linear_gradient(
                    std::f32::consts::FRAC_PI_2,
                    [(0.0, bg), (0.12, bg), (0.55, bg.alpha(0.0))],
                ),
        )
}

pub fn folder(name: &str, k: &Kit) -> El {
    source_icon(name, &FOLDER, k)
}

pub fn source_icon(name: &str, glyph: &'static Icon, k: &Kit) -> El {
    let colors = if k.dark {
        [
            "#75c3aa", "#e8a665", "#90b9e9", "#d2a6e2", "#ef9879", "#70c3cd",
        ]
    } else {
        [
            "#438772", "#bc7436", "#5484bf", "#9969a6", "#bd6743", "#408b99",
        ]
    };
    let index = name.bytes().map(usize::from).sum::<usize>() % colors.len();
    icon(glyph, 21.0).color(color(colors[index]))
}

pub fn section(k: &Kit, glyph: &'static Icon, label: &str, count: Option<usize>) -> El {
    row()
        .w_full()
        .min_h(28.0)
        .center_y()
        .gap(8.0)
        .child(icon(glyph, 18.0).color(k.c.icon_base))
        .child(
            text(label.to_owned())
                .font(heading(k, 16.0))
                .color(k.c.text_base),
        )
        .children(count.map(|n| {
            row()
                .px(6.0)
                .py(2.0)
                .radius(5.0)
                .fill(k.c.layer_01)
                .child(text(n.to_string()).font(k.ty.small).color(k.c.text_muted))
        }))
}

macro_rules! glyph {
    ($id:ident, $path:literal) => {
        pub static $id: Icon = Icon {
            name: concat!("pail-", stringify!($id)),
            view: 24.0,
            body: concat!(r#"<path fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" d=""#, $path, r#""/>"#),
        };
    };
}
glyph!(
    FOLDER,
    "M2 6a2 2 0 0 1 2-2h5l3 3h8a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2zM3 10h18"
);
glyph!(PLUS, "M5 12h14M12 5v14");
glyph!(REFRESH, "M4 4v6h6M4.5 9A8 8 0 1 1 5 16");
glyph!(
    SETTINGS,
    "M3 7h3m4 0h11M3 17h11m4 0h3M10 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0M18 17a2 2 0 1 1-4 0 2 2 0 1 1 4 0"
);
glyph!(
    TERMINAL,
    "M4 4h16a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1M7 9l3 3-3 3m6 0h4"
);
glyph!(PROMPT, "M4 6l6 6-6 6m9 0h7");
glyph!(STOP, "M6 6h12v12H6z");
glyph!(TRASH, "M4 6h16m-11 0V3h6v3m-9 0 1 15h10l1-15M10 10v7m4-7v7");
glyph!(PORT, "M8 3v5m8-5v5M5 8h14v3a7 7 0 0 1-14 0zM12 18v3");
glyph!(SHIELD, "M12 2 4 5v6q0 7 8 11 8-4 8-11V5zM9 12h6");
glyph!(EXTERNAL, "M6 18 18 6M7 6h11v11");
glyph!(CODE, "M8 6l-6 6 6 6m8-12 6 6-6 6M14 3l-4 18");
glyph!(STAR, "M12 2v20M2 12h20M5 5l14 14M5 19 19 5");
glyph!(
    CLOUD,
    "M6 19a5 5 0 0 1-1-9.9A7 7 0 0 1 18.6 10 4.5 4.5 0 0 1 18 19Z"
);
glyph!(
    SERVER,
    "M4 3h16a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2ZM4 13h16a2 2 0 0 1 2 2v4a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-4a2 2 0 0 1 2-2ZM6 7h1m-1 10h1"
);
glyph!(MAC, "M3 4h18v13H3zM1 20h22");
glyph!(FILTER, "M3 6h18M6 12h12M10 18h4");
glyph!(DOWN, "M6 9l6 6 6-6");
