//! The Settings dialog: opening and closing it, its pages, and the choices it saves.

use super::*;

/// Settings… (⌘,), and the button in the sidebar's footer. Not over the New Sandbox form.
pub(super) fn open_settings(s: &mut State, _: &mut Tx) {
    if !menu::enabled(s).settings {
        return;
    }
    s.modal = Modal::Settings;
    start_account_check(s);
}

pub(super) fn close_settings(s: &mut State) {
    if s.settings_open() {
        s.modal = Modal::None
    }
    s.key_entry = None;
    s.account_error = None;
}

/// A page in Settings' sidebar. A key typed on Accounts doesn't outlast leaving it.
pub(super) fn settings_page(s: &mut State, page: Page) {
    s.settings_page = page;
    if page != Page::Accounts {
        s.key_entry = None
    }
}

/// Appearance: Pail's colours change at once, and the window's title bar with them.
pub(super) fn pick_scheme(s: &mut State, scheme: Scheme) {
    s.scheme = scheme;
    scheme.save(&mut s.prefs);
    s.handle.set_color_scheme(scheme.native());
}

pub(super) fn pick_open_in(s: &mut State, choice: OpenIn) {
    s.open_in = choice;
    choice.save(&mut s.prefs);
}
