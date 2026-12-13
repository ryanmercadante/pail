//! Pail's keyboard shortcuts: the menu bar's, defined here once so the Shortcuts page in Settings
//! lists exactly what the menus use, and the keys the window and its dialogs answer to.

use rune::{El, Shortcut, col, row};
use rune_kit::{Keybind, Kit};

use crate::ui::settings;

pub const NEW_SANDBOX: &str = "cmd+n";
pub const OPEN_SESSION: &str = "cmd+o";
pub const OPEN_SHELL: &str = "shift+cmd+o";
pub const REFRESH: &str = "cmd+r";
pub const SETTINGS: &str = "cmd+,";
/// The app menu's Quit, which Rune adds.
const QUIT: &str = "cmd+q";

pub fn parse(shortcut: &str) -> Shortcut {
    shortcut.parse().expect("a valid shortcut")
}

/// What a row's keys are: a menu shortcut, or keys the window answers to, any one of which works.
enum Keys {
    Menu(&'static str),
    Any(&'static [&'static str]),
}

/// A section of the Shortcuts page: its key, its heading, and each row's action and keys.
struct Group {
    key: &'static str,
    heading: &'static str,
    rows: &'static [(&'static str, Keys)],
}

const GROUPS: &[Group] = &[
    Group {
        key: "shortcuts-sandboxes",
        heading: "Sandboxes",
        rows: &[
            ("New sandbox", Keys::Menu(NEW_SANDBOX)),
            (
                "Open the selected sandbox's session",
                Keys::Menu(OPEN_SESSION),
            ),
            (
                "Open a shell in the selected sandbox",
                Keys::Menu(OPEN_SHELL),
            ),
            ("Refresh the list", Keys::Menu(REFRESH)),
            (
                "Select the previous or next sandbox",
                Keys::Any(&["↑", "↓"]),
            ),
            ("Open the selected search result", Keys::Any(&["↩"])),
            ("Clear the search field", Keys::Any(&["Esc"])),
        ],
    },
    Group {
        key: "shortcuts-dialogs",
        heading: "Dialogs",
        rows: &[
            ("Create the sandbox, or confirm Remove", Keys::Any(&["↩"])),
            ("Close the dialog", Keys::Any(&["Esc"])),
        ],
    },
    Group {
        key: "shortcuts-app",
        heading: "Pail",
        rows: &[
            ("Settings", Keys::Menu(SETTINGS)),
            ("Quit Pail", Keys::Menu(QUIT)),
        ],
    },
];

/// The Shortcuts page of Settings.
pub fn page(k: &Kit) -> El {
    let sections = GROUPS.iter().map(|Group { key, heading, rows }| {
        let rows = rows
            .iter()
            .enumerate()
            .map(|(i, (action, keys))| {
                let caps = match keys {
                    Keys::Menu(shortcut) => Keybind::new(&parse(shortcut).menu_keycaps()).build(k),
                    Keys::Any(each) => each.iter().fold(row().gap(6.0).center_y(), |caps, key| {
                        caps.child(Keybind::new(&[key]).build(k))
                    }),
                };
                settings::setting(
                    &format!("{key}-{i}"),
                    settings::title(k, *action).key("action"),
                    caps.key("keys"),
                )
            })
            .collect();
        settings::section(k, key, heading, rows)
    });
    col().children(sections).child(
        settings::description(k, "Stop Sandbox and Remove Sandbox… are in the File menu.")
            .key("shortcuts-menu-note"),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shortcut_parses() {
        for shortcut in [NEW_SANDBOX, OPEN_SESSION, REFRESH, SETTINGS, QUIT] {
            assert!(shortcut.parse::<Shortcut>().is_ok(), "{shortcut}");
        }
    }
}
