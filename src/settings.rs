//! Pail's settings, kept with `rune::prefs` in Application Support, and the Settings dialog
//! (Pail ▸ Settings…, ⌘,): a sidebar of pages, General (which app Open opens sessions in) and
//! Accounts (the accounts agents sign in with, [`crate::accounts`]), each a card of rows with
//! their controls on the right.

use rune::prefs::Prefs;
use rune::{El, Icon, ScrollSpec, Tx, col, el, icon, row, spacer, text};
use rune_kit::{Dialog, IconButton, IconButtonVariant, Kit, SegmentedControl, glyphs};
use serde::{Deserialize, Serialize};
/// The folder in Application Support Pail's settings live in.
pub const PREFS_ID: &str = "dev.pail.Pail";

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
        prefs.get(OPEN_IN).unwrap_or(if rex_installed { OpenIn::Rex } else { OpenIn::Terminal })
    }

    pub fn save(self, prefs: &mut Prefs) {
        if let Err(e) = prefs.set(OPEN_IN, &self) {
            eprintln!("pail: couldn't save settings: {e}");
        }
    }
}

/// A page of the Settings dialog, picked in its sidebar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    General,
    Accounts,
}

impl Page {
    const ALL: [Page; 2] = [Page::General, Page::Accounts];

    pub fn title(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Accounts => "Accounts",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Page::General => "general",
            Page::Accounts => "accounts",
        }
    }

    fn icon(self) -> &'static Icon {
        match self {
            Page::General => &GENERAL_ICON,
            Page::Accounts => &ACCOUNTS_ICON,
        }
    }
}

static GENERAL_ICON: Icon = Icon {
    name: "pail-settings-general",
    view: 16.0,
    body: r#"<path d="M2.5 5h11M2.5 11h11" stroke="currentColor" stroke-linecap="round"/><circle cx="10" cy="5" r="1.75" fill="var(--bg, #000)" stroke="currentColor"/><circle cx="6" cy="11" r="1.75" fill="var(--bg, #000)" stroke="currentColor"/>"#,
};

static ACCOUNTS_ICON: Icon = Icon {
    name: "pail-settings-accounts",
    view: 16.0,
    body: r#"<circle cx="8" cy="5.5" r="2.75" stroke="currentColor"/><path d="M2.75 13.5c.6-2.4 2.7-4 5.25-4s4.65 1.6 5.25 4" stroke="currentColor" stroke-linecap="round"/>"#,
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
    pub go: fn(&mut S, Page),
    pub pick: fn(&mut S, OpenIn),
    pub close: fn(&mut S),
}

/// The Settings dialog on `layer`, showing `v.page`. `accounts` is the Accounts page.
pub fn dialog<S: 'static>(v: View<S>, accounts: El, k: &Kit, layer: &mut Vec<El>) {
    let go = v.go;
    let nav = Page::ALL.into_iter().fold(col().key("settings-nav").w(NAV_W).h_full().fill(k.c.bg_deep).px(10.0).pt(14.0).gap(2.0), |nav, page| {
        let here = page == v.page;
        nav.child(row().key(format!("settings-nav-{}", page.id())).role("tab").label(page.title())
            .w_full().h(30.0).px(10.0).gap(10.0).center_y().radius(6.0)
            .fill(if here { k.c.layer_03 } else { rune::Color::TRANSPARENT })
            .hover(if here { rune::Color::TRANSPARENT } else { k.c.hover })
            .on_press(move |s: &mut S| go(s, page))
            .child(icon(page.icon(), 16.0).color(if here { k.c.icon_base } else { k.c.icon_muted }))
            .child(text(page.title()).font(k.ty.ui).color(if here { k.c.text_base } else { k.c.text_muted })))
    });

    let close = v.close;
    let top = row().key("settings-top").w_full().h(48.0).pl(24.0).pr(12.0).gap(8.0).center_y()
        .child(text("Settings").font(k.ty.ui).color(k.c.text_muted))
        .child(text("/").font(k.ty.ui).color(k.c.text_faint))
        .child(text(v.page.title()).key("settings-crumb").font(k.ty.ui).color(k.c.text_base))
        .child(spacer())
        .child(IconButton::new(&glyphs::CLOSE).variant(IconButtonVariant::Ghost).label("Close").help("Close (Esc)")
            .on_press(move |s: &mut S| close(s)).build(k).key("settings-close"));

    let page = match v.page {
        Page::General => general(&v, k),
        Page::Accounts => accounts,
    };
    let content = col().key("settings-content").grow(1.0).min_w(0.0).h_full()
        .child(top)
        .child(el().w_full().h(1.0).fill(k.c.border_muted))
        .child(col().key("settings-page").w_full().grow(1.0).shrink().min_h(0.0).scroll(ScrollSpec::default())
            .child(page.key(format!("settings-page-{}", v.page.id())).w_full().px(28.0).pt(20.0).pb(28.0).gap(24.0)));

    Dialog::new("settings-dialog", "Settings")
        .open(true)
        .header(false)
        .width(WIDTH)
        .height(HEIGHT)
        .on_close(close)
        .child(row().key("settings").w_full().h_full()
            .child(nav)
            .child(el().w(1.0).h_full().fill(k.c.border_muted))
            .child(content))
        .build(k, layer);
}

/// General: where Open runs a sandbox's agent.
fn general<S: 'static>(v: &View<S>, k: &Kit) -> El {
    let (what, control) = if v.rex_installed {
        const CHOICES: [OpenIn; 2] = [OpenIn::Terminal, OpenIn::Rex];
        let pick = v.pick;
        let picker = SegmentedControl::new(&CHOICES.map(OpenIn::label), CHOICES.iter().position(|c| *c == v.chosen))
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
        ("A Terminal window for each session. Install Rex to open sessions there instead.",
         text("Terminal").key("settings-open-in-only").font(k.ty.ui).color(k.c.text_muted))
    };
    let mut copy = col().gap(2.0).child(title(k, "Open sessions in")).child(description(k, what));
    if v.rex_installed && v.chosen == OpenIn::Rex {
        copy = copy.child(description(k, "To switch Rex to the sandbox's session as it opens, turn on Remote Control in Rex's settings. Otherwise it's in Rex's sidebar.").key("settings-rex-note"));
    }
    col().child(section(k, "settings-sessions", "Sessions", vec![setting("settings-open-in-row", copy, control)]))
}

/// A titled card of rows with hairlines between them, as T3 Code's and OpenCode's settings
/// have them.
pub fn section(k: &Kit, key: &str, heading: &str, rows: Vec<El>) -> El {
    let n = rows.len();
    let card = rows.into_iter().enumerate().fold(col().key(format!("{key}-card")).w_full().radius(8.0).fill(k.c.layer_01).border(1.0, k.c.border_muted).px(16.0), |card, (i, r)| {
        let card = card.child(r);
        if i + 1 < n { card.child(el().w_full().h(1.0).fill(k.c.border_muted)) } else { card }
    });
    col().key(key).w_full().gap(10.0)
        .child(text(heading).key("heading").font(k.ty.ui_medium).color(k.c.text_base))
        .child(card)
}

/// A row of a [`section`]: what it is on the left (`copy`), its control on the right.
pub fn setting(key: &str, copy: El, control: El) -> El {
    row().key(key).w_full().py(12.0).gap(16.0).center_y()
        .child(copy.grow(1.0).shrink().min_w(0.0))
        .child(control)
}

/// A row's name.
pub fn title(k: &Kit, s: impl Into<String>) -> El {
    text(s.into()).font(k.ty.ui_medium).color(k.c.text_base).wrap()
}

/// A row's explanation, under its name.
pub fn description(k: &Kit, s: impl Into<String>) -> El {
    text(s.into()).font(k.ty.small).color(k.c.text_muted).wrap()
}

#[cfg(test)]
mod tests {
    use super::*;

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
