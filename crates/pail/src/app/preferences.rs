//! The Settings dialog: opening and closing it, its pages, and the choices it saves.

use super::*;

/// Settings… (⌘,), and the button in the sidebar's footer. Not over the New Sandbox form.
pub(super) fn open_settings(s: &mut State, _: &mut Tx) {
    if !menu::enabled(s).settings {
        return;
    }
    s.modal = Modal::Settings(None);
    start_account_check(s);
    cloud::load(s);
}

pub(super) fn accounts_for_draft(s: &mut State) {
    if s.draft().is_some_and(|d| !d.creating)
        && let Modal::NewSandbox(draft) = std::mem::replace(&mut s.modal, Modal::None)
    {
        s.modal = Modal::Settings(Some(draft));
        s.settings_page = Page::Accounts;
        start_account_check(s);
    }
}

pub(super) fn close_settings(s: &mut State) {
    s.cloud.clear();
    if let Modal::Settings(draft) = &mut s.modal {
        s.modal = draft.take().map_or(Modal::None, Modal::NewSandbox)
    }
    s.key_entry = None;
    s.account_error = None;
}

/// A page in Settings' sidebar. A key typed on Accounts doesn't outlast leaving it.
pub(super) fn settings_page(s: &mut State, page: Page) {
    s.settings_page = page;
    if page == Page::Cloud {
        cloud::load(s);
    } else {
        s.cloud.clear();
    }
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
