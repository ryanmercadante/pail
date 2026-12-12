//! Pail's settings, kept with `rune::prefs` in Application Support, and the Settings dialog
//! (Pail ▸ Settings…, ⌘,): a sidebar of pages, General (which app Open opens sessions in),
//! Appearance (light, dark or the system's) and Accounts (the accounts agents sign in with,
//! [`crate::ui::accounts`]), each a card of rows with their controls on the right.

use rune::prefs::Prefs;
use rune::{Color, El, Icon, ScrollSpec, Tx, col, el, icon, row, spacer, text};
use rune_kit::{Dialog, IconButton, IconButtonVariant, Kit, Palette, SegmentedControl, glyphs};
use serde::{Deserialize, Serialize};
use std::io;
use std::path::Path;

/// The folder in Application Support Pail's settings live in, named for Pail's bundle ID.
pub const PREFS_ID: &str = "dev.ryanmerc.Pail";

/// Where Pail 0.1.0 kept them, before the bundle ID moved to ryanmerc.dev.
const OLD_PREFS_ID: &str = "dev.pail.Pail";

/// Pail's settings. The first time, it moves 0.1.0's folder to the new name, so they carry over.
pub fn open_prefs() -> Prefs {
    open_moving(Prefs::open)
}

/// The settings `open` gives for [`PREFS_ID`], after moving [`OLD_PREFS_ID`]'s folder beside it
/// to its place when only the old one is there.
fn open_moving(open: impl Fn(&str) -> Prefs) -> Prefs {
    let prefs = open(PREFS_ID);
    let Some(new) = prefs.path().and_then(Path::parent).map(Path::to_path_buf) else {
        return prefs;
    };
    let Some(old) = new.parent().map(|base| base.join(OLD_PREFS_ID)) else {
        return prefs;
    };
    match move_folder(&old, &new) {
        Ok(true) => open(PREFS_ID),
        Ok(false) => prefs,
        Err(e) => {
            eprintln!(
                "pail: couldn't move settings from {} to {}: {e}",
                old.display(),
                new.display()
            );
            prefs
        }
    }
}

/// Moves `old` to `new` when `old` is there and `new` isn't, and says whether it did.
fn move_folder(old: &Path, new: &Path) -> io::Result<bool> {
    if !old.is_dir() || new.exists() {
        return Ok(false);
    }
    std::fs::rename(old, new).map(|()| true)
}

/// The key for [`OpenIn`].
const OPEN_IN: &str = "open_sessions_in";

/// The app Open runs a sandbox's agent in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OpenIn {
    Terminal,
    Rex,
}

impl OpenIn {
    pub fn label(self) -> &'static str {
        match self {
            OpenIn::Terminal => "Terminal",
            OpenIn::Rex => "Rex",
        }
    }

    /// The saved choice, or Rex when it's installed and nothing was chosen yet.
    pub fn saved(prefs: &Prefs, rex_installed: bool) -> OpenIn {
        prefs.get(OPEN_IN).unwrap_or(if rex_installed {
            OpenIn::Rex
        } else {
            OpenIn::Terminal
        })
    }

    pub fn save(self, prefs: &mut Prefs) {
        if let Err(e) = prefs.set(OPEN_IN, &self) {
            eprintln!("pail: couldn't save settings: {e}");
        }
    }
}

/// The key for [`Scheme`].
const SCHEME: &str = "color_scheme";

/// Light or dark: Pail's colours and its window's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scheme {
    /// As macOS is set.
    #[default]
    System,
    Light,
    Dark,
}

impl Scheme {
    const ALL: [Scheme; 3] = [Scheme::System, Scheme::Light, Scheme::Dark];

    fn label(self) -> &'static str {
        match self {
            Scheme::System => "System",
            Scheme::Light => "Light",
            Scheme::Dark => "Dark",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Scheme::System => "system",
            Scheme::Light => "light",
            Scheme::Dark => "dark",
        }
    }

    /// Whether to draw dark while macOS is dark or not.
    pub fn dark(self, system_dark: bool) -> bool {
        match self {
            Scheme::System => system_dark,
            Scheme::Light => false,
            Scheme::Dark => true,
        }
    }

    /// The window's own light or dark: its title bar, menus and the like.
    pub fn native(self) -> rune::ColorScheme {
        match self {
            Scheme::System => rune::ColorScheme::System,
            Scheme::Light => rune::ColorScheme::Light,
            Scheme::Dark => rune::ColorScheme::Dark,
        }
    }

    pub fn saved(prefs: &Prefs) -> Scheme {
        prefs.get(SCHEME).unwrap_or_default()
    }

    pub fn save(self, prefs: &mut Prefs) {
        if let Err(e) = prefs.set(SCHEME, &self) {
            eprintln!("pail: couldn't save settings: {e}");
        }
    }
}

/// A page of the Settings dialog, picked in its sidebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    General,
    Appearance,
    Accounts,
    Shortcuts,
}

impl Page {
    const ALL: [Page; 4] = [
        Page::General,
        Page::Appearance,
        Page::Accounts,
        Page::Shortcuts,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Appearance => "Appearance",
            Page::Accounts => "Accounts",
            Page::Shortcuts => "Shortcuts",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Page::General => "general",
            Page::Appearance => "appearance",
            Page::Accounts => "accounts",
            Page::Shortcuts => "shortcuts",
        }
    }

    fn icon(self) -> &'static Icon {
        match self {
            Page::General => &GENERAL_ICON,
            Page::Appearance => &APPEARANCE_ICON,
            Page::Accounts => &ACCOUNTS_ICON,
            Page::Shortcuts => &SHORTCUTS_ICON,
        }
    }
}

static GENERAL_ICON: Icon = Icon {
    name: "pail-settings-general",
    view: 16.0,
    body: r#"<path d="M2.5 5h11M2.5 11h11" stroke="currentColor" stroke-linecap="round"/><circle cx="10" cy="5" r="1.75" fill="var(--bg, #000)" stroke="currentColor"/><circle cx="6" cy="11" r="1.75" fill="var(--bg, #000)" stroke="currentColor"/>"#,
};

static APPEARANCE_ICON: Icon = Icon {
    name: "pail-settings-appearance",
    view: 16.0,
    body: r#"<circle cx="8" cy="8" r="5.75" stroke="currentColor"/><path d="M8 2.25a5.75 5.75 0 0 1 0 11.5z" fill="currentColor"/>"#,
};

static ACCOUNTS_ICON: Icon = Icon {
    name: "pail-settings-accounts",
    view: 16.0,
    body: r#"<circle cx="8" cy="5.5" r="2.75" stroke="currentColor"/><path d="M2.75 13.5c.6-2.4 2.7-4 5.25-4s4.65 1.6 5.25 4" stroke="currentColor" stroke-linecap="round"/>"#,
};

static SHORTCUTS_ICON: Icon = Icon {
    name: "pail-settings-shortcuts",
    view: 16.0,
    body: r#"<rect x="1.75" y="4" width="12.5" height="8.5" rx="1.5" stroke="currentColor"/><path d="M4.5 6.75h1M7.5 6.75h1M10.5 6.75h1M5.5 9.75h5" stroke="currentColor" stroke-linecap="round"/>"#,
};

const NAV_W: f32 = 184.0;
const WIDTH: f32 = 780.0;
const HEIGHT: f32 = 480.0;

/// What the Settings dialog shows and what its controls do.
pub struct View<S> {
    pub page: Page,
    /// What Open uses now. Rex is offered only while it's installed.
    pub chosen: OpenIn,
    pub rex_installed: bool,
    pub scheme: Scheme,
    pub pick_scheme: fn(&mut S, Scheme),
    pub go: fn(&mut S, Page),
    pub pick: fn(&mut S, OpenIn),
    pub close: fn(&mut S),
}

/// The Settings dialog on `layer`, showing `v.page`. `accounts` is the Accounts page.
pub fn dialog<S: 'static>(v: View<S>, accounts: El, k: &Kit, layer: &mut Vec<El>) {
    let go = v.go;
    let nav = Page::ALL.into_iter().fold(
        col()
            .key("settings-nav")
            .w(NAV_W)
            .h_full()
            .fill(k.c.bg_deep)
            .px(10.0)
            .pt(14.0)
            .gap(2.0),
        |nav, page| {
            let here = page == v.page;
            nav.child(
                row()
                    .key(format!("settings-nav-{}", page.id()))
                    .role("tab")
                    .label(page.title())
                    .w_full()
                    .h(30.0)
                    .px(10.0)
                    .gap(10.0)
                    .center_y()
                    .radius(6.0)
                    .fill(if here {
                        k.c.layer_03
                    } else {
                        rune::Color::TRANSPARENT
                    })
                    .hover(if here {
                        rune::Color::TRANSPARENT
                    } else {
                        k.c.hover
                    })
                    .on_press(move |s: &mut S| go(s, page))
                    .child(icon(page.icon(), 16.0).color(if here {
                        k.c.icon_base
                    } else {
                        k.c.icon_muted
                    }))
                    .child(text(page.title()).font(k.ty.ui).color(if here {
                        k.c.text_base
                    } else {
                        k.c.text_muted
                    })),
            )
        },
    );

    let close = v.close;
    let top = row()
        .key("settings-top")
        .w_full()
        .h(48.0)
        .pl(24.0)
        .pr(12.0)
        .gap(8.0)
        .center_y()
        .child(text("Settings").font(k.ty.ui).color(k.c.text_muted))
        .child(text("/").font(k.ty.ui).color(k.c.text_faint))
        .child(
            text(v.page.title())
                .key("settings-crumb")
                .font(k.ty.ui)
                .color(k.c.text_base),
        )
        .child(spacer())
        .child(
            IconButton::new(&glyphs::CLOSE)
                .variant(IconButtonVariant::Ghost)
                .label("Close")
                .help("Close (Esc)")
                .on_press(move |s: &mut S| close(s))
                .build(k)
                .key("settings-close"),
        );

    let page = match v.page {
        Page::General => general(&v, k),
        Page::Appearance => appearance(&v, k),
        Page::Accounts => accounts,
        Page::Shortcuts => crate::ui::shortcuts::page(k),
    };
    let content = col()
        .key("settings-content")
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .child(top)
        .child(el().w_full().h(1.0).fill(k.c.border_muted))
        .child(
            col()
                .key("settings-page")
                .w_full()
                .grow(1.0)
                .shrink()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(
                    page.key(format!("settings-page-{}", v.page.id()))
                        .w_full()
                        .px(28.0)
                        .pt(20.0)
                        .pb(28.0)
                        .gap(24.0),
                ),
        );

    Dialog::new("settings-dialog", "Settings")
        .open(true)
        .header(false)
        .width(WIDTH)
        .height(HEIGHT)
        .on_close(close)
        .child(
            row()
                .key("settings")
                .w_full()
                .h_full()
                .child(nav)
                .child(el().w(1.0).h_full().fill(k.c.border_muted))
                .child(content),
        )
        .build(k, layer);
}

/// General: where Open runs a sandbox's agent.
fn general<S: 'static>(v: &View<S>, k: &Kit) -> El {
    let (what, control) = if v.rex_installed {
        const CHOICES: [OpenIn; 2] = [OpenIn::Terminal, OpenIn::Rex];
        let pick = v.pick;
        let picker = SegmentedControl::new(
            &CHOICES.map(OpenIn::label),
            CHOICES.iter().position(|c| *c == v.chosen),
        )
        .label("Open sessions in")
        .width(Some(180.0))
        .on_pick(move |s: &mut S, i: usize, _: &mut Tx| pick(s, CHOICES[i]))
        .build(k)
        .key("settings-open-in");
        let what = match v.chosen {
            OpenIn::Terminal => "A Terminal window for each session.",
            OpenIn::Rex => "A Rex session named after the sandbox. Opening it again adds a tab.",
        };
        (what, picker)
    } else {
        (
            "A Terminal window for each session. Install Rex to open sessions there instead.",
            text("Terminal")
                .key("settings-open-in-only")
                .font(k.ty.ui)
                .color(k.c.text_muted),
        )
    };
    let mut copy = col()
        .gap(2.0)
        .child(title(k, "Open sessions in"))
        .child(description(k, what));
    if v.rex_installed && v.chosen == OpenIn::Rex {
        copy = copy.child(description(k, "To switch Rex to the sandbox's session as it opens, turn on Remote Control in Rex's settings. Otherwise it's in Rex's sidebar.").key("settings-rex-note"));
    }
    col().child(section(
        k,
        "settings-sessions",
        "Sessions",
        vec![setting("settings-open-in-row", copy, control)],
    ))
}

/// Appearance: light, dark or the system's, each a card with a little Pail in it.
fn appearance<S: 'static>(v: &View<S>, k: &Kit) -> El {
    let pick = v.pick_scheme;
    let cards = Scheme::ALL.into_iter().fold(
        row().key("settings-schemes").w_full().gap(12.0),
        |cards, scheme| {
            let here = scheme == v.scheme;
            cards.child(
                col()
                    .key(format!("settings-scheme-{}", scheme.id()))
                    .role("radio")
                    .label(scheme.label())
                    .checked(here)
                    .grow(1.0)
                    .min_w(0.0)
                    .padding(8.0)
                    .gap(8.0)
                    .items_center()
                    .radius(10.0)
                    .fill(k.c.layer_01)
                    .border(
                        if here { 2.0 } else { 1.0 },
                        if here {
                            k.c.border_focus
                        } else {
                            k.c.border_muted
                        },
                    )
                    .hover(k.c.hover)
                    .on_press(move |s: &mut S| pick(s, scheme))
                    .child(preview(scheme))
                    .child(text(scheme.label()).font(k.ty.ui).color(if here {
                        k.c.text_base
                    } else {
                        k.c.text_muted
                    })),
            )
        },
    );
    col().child(
        col()
            .key("settings-scheme")
            .w_full()
            .gap(10.0)
            .child(
                text("Color scheme")
                    .key("heading")
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base),
            )
            .child(cards),
    )
}

const PREVIEW: (f32, f32) = (150.0, 88.0);

/// A little Pail window in `scheme`'s colours: System's is half light, half dark.
fn preview(scheme: Scheme) -> El {
    let (w, h) = PREVIEW;
    let light = Kit::neutral(false);
    let dark = Kit::neutral(true);
    let frame = el().size(w, h).radius(6.0).clip_rounded(6.0);
    match scheme {
        Scheme::Light => frame.child(mock(&light.c)),
        Scheme::Dark => frame.child(mock(&dark.c)),
        Scheme::System => frame.child(mock(&light.c)).child(
            el().absolute(w / 2.0, 0.0)
                .size(w / 2.0, h)
                .clip_rounded(0.0)
                .child(mock(&dark.c).absolute(-w / 2.0, 0.0)),
        ),
    }
}

/// The window [`preview`] draws: a sidebar of rows, a title, a card of statuses and a field.
fn mock(c: &Palette) -> El {
    let (w, h) = PREVIEW;
    let side = 34.0;
    let bar = |x: f32, y: f32, bw: f32, bh: f32, fill: Color| {
        el().absolute(x, y).size(bw, bh).radius(bh / 2.0).fill(fill)
    };
    let status = |y: f32, dot: Color| {
        row()
            .absolute(5.0, y)
            .gap(3.0)
            .center_y()
            .child(el().size(3.0, 3.0).radius(1.5).fill(dot))
            .child(el().size(16.0, 2.5).radius(1.25).fill(c.layer_03))
    };
    el().size(w, h)
        .fill(c.bg_base)
        .child(el().absolute(0.0, 0.0).size(side, h).fill(c.bg_deep))
        .child(el().absolute(side, 0.0).size(1.0, h).fill(c.border_muted))
        .child(
            el().absolute(6.0, 8.0)
                .size(side - 12.0, 6.0)
                .radius(3.0)
                .border(1.0, c.border_base),
        )
        .child(bar(6.0, 20.0, side - 12.0, 5.0, c.layer_03))
        .child(bar(6.0, 29.0, side - 12.0, 5.0, c.layer_03))
        .child(bar(6.0, 38.0, side - 12.0, 5.0, c.layer_03))
        .child(bar(side + 40.0, 10.0, 34.0, 7.0, c.layer_03))
        .child(bar(side + 10.0, 26.0, 46.0, 4.0, c.layer_02))
        .child(bar(side + 10.0, 34.0, 32.0, 4.0, c.layer_02))
        .child(
            el().absolute(w - 38.0, 8.0)
                .size(30.0, 32.0)
                .radius(4.0)
                .fill(c.layer_01)
                .border(1.0, c.border_muted)
                .child(status(5.0, c.success.fg))
                .child(status(14.0, c.info.fg))
                .child(status(23.0, c.warning.fg)),
        )
        .child(
            row()
                .absolute(side + 8.0, h - 19.0)
                .size(w - side - 16.0, 12.0)
                .px(4.0)
                .center_y()
                .radius(6.0)
                .fill(c.layer_01)
                .border(1.0, c.border_muted)
                .child(el().size(24.0, 2.5).radius(1.25).fill(c.layer_03))
                .child(spacer())
                .child(el().size(6.0, 6.0).radius(3.0).fill(c.bg_accent)),
        )
}

/// A titled card of rows with hairlines between them, as T3 Code's and OpenCode's settings
/// have them.
pub fn section(k: &Kit, key: &str, heading: &str, rows: Vec<El>) -> El {
    let n = rows.len();
    let card = rows.into_iter().enumerate().fold(
        col()
            .key(format!("{key}-card"))
            .w_full()
            .radius(8.0)
            .fill(k.c.layer_01)
            .border(1.0, k.c.border_muted)
            .px(16.0),
        |card, (i, r)| {
            let card = card.child(r);
            if i + 1 < n {
                card.child(el().w_full().h(1.0).fill(k.c.border_muted))
            } else {
                card
            }
        },
    );
    col()
        .key(key)
        .w_full()
        .gap(10.0)
        .child(
            text(heading)
                .key("heading")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(card)
}

/// A row of a [`section`]: what it is on the left (`copy`), its control on the right.
pub fn setting(key: &str, copy: El, control: El) -> El {
    row()
        .key(key)
        .w_full()
        .py(12.0)
        .gap(16.0)
        .center_y()
        .child(copy.grow(1.0).shrink().min_w(0.0))
        .child(control)
}

/// A row's name.
pub fn title(k: &Kit, s: impl Into<String>) -> El {
    text(s.into())
        .font(k.ty.ui_medium)
        .color(k.c.text_base)
        .wrap()
}

/// A row's explanation, under its name.
pub fn description(k: &Kit, s: impl Into<String>) -> El {
    text(s.into()).font(k.ty.small).color(k.c.text_muted).wrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// An empty Application Support of the test's own, and an opener for settings in it.
    fn support(name: &str) -> (PathBuf, impl Fn(&str) -> Prefs) {
        let base = std::env::temp_dir().join(format!("pail test {}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let at = base.clone();
        (base, move |id: &str| {
            Prefs::at(at.join(id).join("prefs.json"))
        })
    }

    #[test]
    fn settings_from_0_1_0_move_to_the_new_folder() {
        let (base, open) = support("move");
        // Rex is installed, so Terminal can only come from the old settings.
        OpenIn::Terminal.save(&mut open(OLD_PREFS_ID));
        let prefs = open_moving(&open);
        assert_eq!(OpenIn::saved(&prefs, true), OpenIn::Terminal);
        assert!(base.join(PREFS_ID).join("prefs.json").is_file());
        assert!(!base.join(OLD_PREFS_ID).exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn settings_already_in_the_new_folder_stay() {
        let (base, open) = support("stay");
        OpenIn::Terminal.save(&mut open(OLD_PREFS_ID));
        OpenIn::Rex.save(&mut open(PREFS_ID));
        assert_eq!(
            OpenIn::saved(&open_moving(&open), false),
            OpenIn::Rex,
            "the new folder wins"
        );
        assert!(
            base.join(OLD_PREFS_ID).join("prefs.json").is_file(),
            "the old one is left alone"
        );

        std::fs::remove_dir_all(base.join(OLD_PREFS_ID)).unwrap();
        assert_eq!(
            OpenIn::saved(&open_moving(&open), false),
            OpenIn::Rex,
            "only the new one"
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn no_settings_yet_makes_no_folders() {
        let (base, open) = support("none");
        assert_eq!(OpenIn::saved(&open_moving(&open), true), OpenIn::Rex);
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 0);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_color_scheme_follows_macos_until_one_is_chosen() {
        let mut prefs = Prefs::memory();
        assert_eq!(Scheme::saved(&prefs), Scheme::System);
        assert!(Scheme::System.dark(true) && !Scheme::System.dark(false));
        assert!(!Scheme::Light.dark(true) && Scheme::Dark.dark(false));
        Scheme::Dark.save(&mut prefs);
        assert_eq!(Scheme::saved(&prefs), Scheme::Dark);
        assert_eq!(serde_json::to_value(Scheme::Light).unwrap(), "light");
        assert_eq!(Scheme::Light.native(), rune::ColorScheme::Light);
    }

    #[test]
    fn rex_is_the_first_choice_when_installed_and_a_choice_is_kept() {
        let mut prefs = Prefs::memory();
        assert_eq!(OpenIn::saved(&prefs, true), OpenIn::Rex);
        assert_eq!(OpenIn::saved(&prefs, false), OpenIn::Terminal);
        OpenIn::Terminal.save(&mut prefs);
        assert_eq!(OpenIn::saved(&prefs, true), OpenIn::Terminal);
        assert_eq!(serde_json::to_value(OpenIn::Rex).unwrap(), "rex");
    }
}
