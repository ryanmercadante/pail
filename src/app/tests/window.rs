//! The window: its panes, the sidebar of sandboxes, and selecting one.

use super::*;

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
    assert_eq!(
        rt.state.sidebar.width(),
        SIDEBAR_MAX,
        "stops at the sidebar's maximum"
    );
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
    assert_eq!(
        rect(&rt, "main-pane")[2],
        DETAIL_MIN,
        "the card keeps its minimum width"
    );
    drag_divider(&mut rt, -60.0);
    assert_layout(&rt, MIN_WINDOW);
}

#[test]
fn a_long_sandbox_name_truncates_while_its_status_stays_whole() {
    let mut rt = runtime((900.0, 600.0));
    drag_divider(&mut rt, 1000.0);
    let status_wide = rect(&rt, &format!("{LONG_NAME}/sandbox-status"));
    let name_wide = rect(&rt, &format!("{LONG_NAME}/label"));
    drag_divider(&mut rt, -(SIDEBAR_MAX - SIDEBAR_MIN));
    assert_eq!(rt.state.sidebar.width(), SIDEBAR_MIN);

    for (sidebar_max, name, status) in [
        (SIDEBAR_MAX, name_wide, status_wide),
        (
            SIDEBAR_MIN,
            rect(&rt, &format!("{LONG_NAME}/label")),
            rect(&rt, &format!("{LONG_NAME}/sandbox-status")),
        ),
    ] {
        assert!(
            name[1] + name[3] <= status[1] && name[0] + name[2] <= sidebar_max,
            "name fits on its own line above status"
        );
        assert!(
            status[0] + status[2] <= sidebar_max,
            "the status is inside a {sidebar_max}-point sidebar"
        );
    }
    assert_eq!(
        rect(&rt, &format!("{LONG_NAME}/sandbox-status"))[2],
        status_wide[2],
        "the status keeps its full width"
    );
    assert!(
        rect(&rt, &format!("{LONG_NAME}/label"))[2] < name_wide[2],
        "the name gives up the space"
    );
}

#[test]
fn every_sample_shows_its_whole_status() {
    let mut rt = runtime((900.0, 600.0));
    drag_divider(&mut rt, 1000.0);
    let status = |rt: &Runtime<State>, name: &str| rect(rt, &format!("{name}/sandbox-status"));
    let wide: Vec<[f32; 4]> = samples().iter().map(|sb| status(&rt, &sb.name)).collect();
    drag_divider(&mut rt, -(SIDEBAR_MAX - SIDEBAR_MIN));
    assert_eq!(rt.state.sidebar.width(), SIDEBAR_MIN);
    for (sb, wide) in samples().iter().zip(wide) {
        let [x, _, w, _] = status(&rt, &sb.name);
        assert!(
            x + w <= SIDEBAR_MIN,
            "{}'s status fits a {SIDEBAR_MIN}-point sidebar",
            sb.name
        );
        assert_eq!(w, wide[2], "{}'s status keeps its full width", sb.name);
    }
}

#[test]
fn the_first_sandbox_starts_selected() {
    let rt = runtime((900.0, 600.0));
    assert_shows(&rt, &samples()[0]);
}

#[test]
fn clicking_a_row_shows_its_sandbox() {
    let mut rt = runtime((900.0, 600.0));
    let all = samples();
    for sb in [&all[3], &all[6], &all[2], &all[1]] {
        click(&mut rt, &sb.name);
        assert_shows(&rt, sb);
    }
}

#[test]
fn arrow_keys_step_through_the_rows_before_anything_has_focus() {
    let mut rt = runtime((900.0, 600.0));
    press(&mut rt, Key::Down);
    assert_shows(&rt, &samples()[1]);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    assert_shows(&rt, &samples()[0]);
    for _ in 0..20 {
        press(&mut rt, Key::Down);
    }
    assert_shows(&rt, samples().last().unwrap());
}

#[test]
fn arrow_keys_step_through_the_rows_after_a_click() {
    let mut rt = runtime((900.0, 600.0));
    click(&mut rt, &samples()[2].name);
    press(&mut rt, Key::Down);
    assert_shows(&rt, &samples()[3]);
    press(&mut rt, Key::Up);
    press(&mut rt, Key::Up);
    assert_shows(&rt, &samples()[1]);
}

#[test]
fn with_nothing_selected_the_card_says_so_and_down_selects_the_first_row() {
    let mut rt = runtime((900.0, 600.0));
    rt.update(|s, _| s.selected = None);
    settle(&mut rt);
    assert_eq!(
        text_of(&rt, "detail-empty").as_deref(),
        Some("No sandbox selected")
    );
    press(&mut rt, Key::Down);
    assert_shows(&rt, &samples()[0]);
}

#[test]
fn a_sidebar_dragged_shut_comes_back_from_the_toggle_button() {
    let mut rt = runtime((900.0, 600.0));
    drag_divider(&mut rt, -1000.0);
    assert!(
        !rt.state.sidebar.is_open(),
        "dragging well past the minimum closes the sidebar"
    );

    let (x, y) = rt.find("sidebar-toggle").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt);
    assert!(rt.state.sidebar.is_open());
    assert_eq!(
        rt.state.sidebar.width(),
        SIDEBAR_MIN,
        "it reopens at the narrowest width it was dragged to"
    );
    assert_layout(&rt, (900.0, 600.0));
}

#[test]
fn search_filters_agents_and_folders_and_keeps_actions_on_visible_rows() {
    let mut rt = runtime((900.0, 600.0));
    click(&mut rt, "sandbox-search");
    rt.paste("CODEX");
    settle(&mut rt);
    assert_eq!(visible(&rt.state).count(), 3);
    assert!(rt.find("claude-api-server").is_none());
    press(&mut rt, Key::Down);
    assert_shows(&rt, &samples()[1]);
    press(&mut rt, Key::Escape);
    assert!(rt.state.search.text.is_empty());
    assert_shows(&rt, &samples()[1]);
    click(&mut rt, "sandbox-search");
    rt.paste("shared-protos");
    settle(&mut rt);
    assert_shows(&rt, &samples()[2]);
    rt.paste("zzz");
    settle(&mut rt);
    assert!(rt.find("search-empty").is_some());
    assert!(selected(&rt.state).is_none());
    assert!(!menu::enabled(&rt.state).open);
    rt.update(|s, _| refresh(s));
    wait_until(&mut rt, |s| !s.listing);
    assert!(selected(&rt.state).is_none());
}

#[test]
fn pressing_return_in_search_opens_the_matching_sandbox() {
    let mut rt = runtime((900.0, 600.0));
    let dir = scripts_dir(&mut rt, "search");
    click(&mut rt, "sandbox-search");
    rt.paste("pail");
    settle(&mut rt);
    press(&mut rt, Key::Enter);
    assert_eq!(opened_paths(&mut rt), [dir.join("codex-pail.command")]);
    let _ = std::fs::remove_dir_all(dir);
}
