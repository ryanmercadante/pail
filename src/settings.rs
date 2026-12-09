//! Pail's settings, kept with `rune::prefs` in Application Support, and the Settings dialog
//! (Pail ▸ Settings…, ⌘,). For now there's one: which app Open opens sessions in.

use rune::El;
use rune::prefs::Prefs;
use rune_kit::{Button, ButtonVariant, Dialog, Kit, RadioGroup, RadioItem};
use rune::{col, row, text};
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

/// The Settings dialog on `layer` while `open`. `chosen` is what Open uses now; Rex is offered
/// only while it's installed.
pub fn dialog<S: 'static>(open: bool, chosen: OpenIn, rex_installed: bool, k: &Kit, layer: &mut Vec<El>, pick: fn(&mut S, OpenIn), close: fn(&mut S)) {
    if !open { return }
    let item = |choice: OpenIn, description: &str| {
        RadioItem::new(choice.label(), chosen == choice).description(description).on_select(move |s: &mut S| pick(s, choice))
    };
    let mut apps = RadioGroup::new().label("Open sessions in")
        .item(item(OpenIn::Terminal, "A Terminal window for each session."));
    if rex_installed {
        apps = apps.item(item(OpenIn::Rex, "A Rex session named after the sandbox. Opening it again adds a tab."));
    }
    let note = (chosen == OpenIn::Rex).then(|| {
        text("To switch Rex to the sandbox's session as it opens, turn on Remote Control in Rex's settings. Otherwise it's in Rex's sidebar.")
            .key("settings-rex-note").font(k.ty.small).color(k.c.text_faint).wrap()
    });
    let body = col().key("settings").w_full().padding(20.0).gap(12.0)
        .child(apps.build(k).key("settings-open-in"))
        .children(note);
    let footer = row().w_full().padding(12.0).justify_end()
        .child(Button::new("Done").variant(ButtonVariant::Submit).on_press(close).build(k).key("settings-done"));
    Dialog::new("settings-dialog", "Settings")
        .open(true)
        .width(440.0)
        .fit()
        .on_close(close)
        .child(body)
        .footer(footer)
        .build(k, layer);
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
