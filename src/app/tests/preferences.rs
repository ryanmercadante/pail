//! The Settings dialog and the choices it keeps.

use super::*;

#[test]
fn settings_lists_the_shortcuts_the_menus_use() {
    let mut rt = runtime((900.0, 600.0));
    click(&mut rt, "settings-button");
    click(&mut rt, "settings-nav-shortcuts");
    assert_eq!(text_of(&rt, "settings-crumb").as_deref(), Some("Shortcuts"));
    let caps = |rt: &Runtime<State>, row: &str| -> Vec<String> {
        (0..3)
            .filter_map(|i| text_of(rt, &format!("{row}/keys/key{i}")))
            .collect()
    };
    let menu = |shortcut: &str| shortcuts::parse(shortcut).menu_keycaps();
    assert_eq!(
        caps(&rt, "shortcuts-sandboxes-0"),
        menu(shortcuts::NEW_SANDBOX)
    );
    assert_eq!(
        caps(&rt, "shortcuts-sandboxes-1"),
        menu(shortcuts::OPEN_SESSION)
    );
    assert_eq!(
        caps(&rt, "shortcuts-sandboxes-2"),
        menu(shortcuts::OPEN_SHELL)
    );
    assert_eq!(caps(&rt, "shortcuts-sandboxes-2"), ["⇧", "⌘", "O"]);
    assert_eq!(caps(&rt, "shortcuts-sandboxes-3"), menu(shortcuts::REFRESH));
    assert_eq!(caps(&rt, "shortcuts-app-0"), menu(shortcuts::SETTINGS));
    assert_eq!(caps(&rt, "shortcuts-sandboxes-0"), ["⌘", "N"]);
    assert_eq!(
        text_of(&rt, "shortcuts-sandboxes-4/action").as_deref(),
        Some("Select the previous or next sandbox")
    );
    assert!(rt.find("shortcuts-menu-note").is_some());
}

#[test]
fn settings_picks_the_app_open_uses_and_keeps_it() {
    let mut rt = runtime((900.0, 600.0));
    assert_eq!(
        text_of(&rt, "detail-open/label").as_deref(),
        Some("Open in Terminal"),
        "Terminal without Rex"
    );
    click(&mut rt, "settings-button");
    assert!(rt.state.settings_open());
    assert_eq!(text_of(&rt, "settings-crumb").as_deref(), Some("General"));
    assert!(
        rt.find("settings-open-in").is_none() && rt.find("settings-open-in-only").is_some(),
        "a menu only when Rex is installed"
    );
    click(&mut rt, "settings-close");
    assert!(!rt.state.settings_open());

    rt.update(|s, _| {
        s.rex = Some(Rex {
            app: "/Applications/Rex.app".into(),
            cli: "/Applications/Rex.app/rex".into(),
        })
    });
    rt.update(open_settings);
    settle(&mut rt);
    choose_open_in(&mut rt, "Rex");
    assert_eq!(rt.state.open_in, OpenIn::Rex);
    assert_eq!(
        rt.state.prefs.get::<OpenIn>("open_sessions_in"),
        Some(OpenIn::Rex),
        "saved"
    );
    assert!(
        rt.find("settings-rex-note").is_some(),
        "says how Rex can switch to the session"
    );
    press(&mut rt, Key::Escape);
    assert!(!rt.state.settings_open(), "Esc closes it");
    assert_eq!(
        text_of(&rt, "detail-open/label").as_deref(),
        Some("Open in Rex")
    );

    // Rex uninstalled since: Open falls back to Terminal and keeps the choice for its return.
    rt.update(|s, _| s.rex = None);
    settle(&mut rt);
    assert_eq!(
        text_of(&rt, "detail-open/label").as_deref(),
        Some("Open in Terminal")
    );
    assert_eq!(rt.state.open_in, OpenIn::Rex);
}

#[test]
fn settings_and_new_sandbox_dont_open_over_each_other() {
    let mut rt = runtime((900.0, 600.0));
    open_new_sandbox(&mut rt);
    rt.update(open_settings);
    assert!(!rt.state.settings_open());
    click(&mut rt, "new-cancel");
    rt.update(open_settings);
    rt.update(new_sandbox);
    assert!(rt.state.settings_open() && !rt.state.draft().is_some());
}

#[test]
fn appearance_picks_light_or_dark_and_keeps_it() {
    let mut rt = runtime((900.0, 600.0));
    assert_eq!(rt.state.scheme, Scheme::System, "as macOS is, to start");
    click(&mut rt, "settings-button");
    click(&mut rt, "settings-nav-appearance");
    assert_eq!(
        text_of(&rt, "settings-crumb").as_deref(),
        Some("Appearance")
    );
    // The chosen card has the focus colour's border, in the colours now showing (macOS is
    // dark in these tests).
    let checked = |rt: &Runtime<State>| {
        let focus = Kit::neutral(rt.state.scheme.dark(true)).c.border_focus;
        rt.elements()
            .into_iter()
            .filter(|e| {
                e.path.contains("/settings-schemes/")
                    && e.role == "radio"
                    && e.border_color == Some(focus)
            })
            .filter_map(|e| e.label)
            .collect::<Vec<_>>()
    };
    assert_eq!(checked(&rt), ["System"]);

    click_scheme(&mut rt, "Light");
    assert_eq!(rt.state.scheme, Scheme::Light);
    assert_eq!(
        rt.state.prefs.get::<Scheme>("color_scheme"),
        Some(Scheme::Light),
        "saved"
    );
    assert_eq!(checked(&rt), ["Light"]);
    click_scheme(&mut rt, "Dark");
    assert_eq!(rt.state.scheme, Scheme::Dark);
    assert_eq!(
        rt.state.prefs.get::<Scheme>("color_scheme"),
        Some(Scheme::Dark)
    );
}

#[test]
fn a_saved_color_scheme_is_used_from_launch() {
    fn dark_saved() -> Prefs {
        let mut prefs = Prefs::memory();
        Scheme::Dark.save(&mut prefs);
        prefs
    }
    let rt = launch_with(
        (900.0, 600.0),
        Backend {
            prefs: dark_saved,
            ..offline()
        },
    );
    assert_eq!(rt.state.scheme, Scheme::Dark);
}

#[test]
fn only_one_dialog_is_ever_open() {
    let mut rt = runtime((900.0, 600.0));
    // Stopped, so Remove… can ask about it.
    click(&mut rt, "codex-pail");
    type Opener = (&'static str, fn(&mut State, &mut Tx));
    let openers: [Opener; 3] = [
        ("New Sandbox", new_sandbox),
        ("Settings", open_settings),
        ("Remove", ask_remove),
    ];
    let showing = |s: &State| {
        (
            s.draft().is_some(),
            s.settings_open(),
            s.removal().is_some(),
        )
    };
    for (first, open) in openers {
        rt.update(open);
        settle(&mut rt);
        let shown = showing(&rt.state);
        assert_eq!(
            [shown.0, shown.1, shown.2]
                .into_iter()
                .filter(|up| *up)
                .count(),
            1,
            "{first} opened, alone"
        );
        for (other, open_other) in openers {
            rt.update(open_other);
            settle(&mut rt);
            assert_eq!(
                showing(&rt.state),
                shown,
                "{other} doesn't open over {first}, or replace it"
            );
        }
        press(&mut rt, Key::Escape);
        rt.update(|s, _| close_settings(s));
        settle(&mut rt);
        assert!(!rt.state.modal.is_open(), "{first} closed");
    }
}
