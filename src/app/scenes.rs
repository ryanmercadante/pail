//! Starting states for headless snapshots: `cargo run -- --snap out.png --scene ready`.

use super::*;

/// A scene: its name, and what it does to a fresh state.
type Scene = (&'static str, fn(&mut State));

pub(super) const SCENES: &[Scene] = &[
    ("ready", |s| sample_scene(s, None)),
    ("no-selection", |s| { sample_scene(s, None); s.selected = None }),
    ("no-workspace", |s| sample_scene(s, Some("shell-scratch"))),
    ("two-workspaces", |s| sample_scene(s, Some("claude-api-server"))),
    ("new-sandbox", |s| { sample_scene(s, None); s.draft.open() }),
    ("new-sandbox-filled", |s| { sample_scene(s, None); s.draft.open(); s.draft.choose("/Users/dev/code/My Website".into()) }),
    ("new-sandbox-taken", |s| { sample_scene(s, None); s.draft.open(); s.draft.choose("/Users/dev/code/pail".into()) }),
    ("new-sandbox-creating", |s| { sample_scene(s, None); s.draft.open(); s.draft.choose("/Users/dev/code/My Website".into()); s.draft.creating = true }),
    ("new-sandbox-failed", |s| {
        sample_scene(s, None);
        s.draft.open();
        s.draft.choose("/Users/dev/code/My Website".into());
        s.draft.error = Some("error: sandbox 'codex-my-website' already exists; connect to the existing sandbox\n  try: sbx run --name codex-my-website".into());
    }),
    ("settings", |s| {
        sample_scene(s, None);
        s.rex = Some(Rex { app: "/Applications/Rex.app".into(), cli: "/Applications/Rex.app/rex".into() });
        s.open_in = OpenIn::Rex;
        s.settings_open = true;
        s.openai = Account::Missing;
    }),
    ("settings-key", |s| {
        sample_scene(s, None);
        s.settings_open = true;
        s.settings_page = Page::Accounts;
        s.openai = Account::Missing;
        s.key_entry = Some(TextEdit::new("sk-proj-not-a-real-key"));
    }),
    ("settings-appearance", |s| {
        sample_scene(s, None);
        s.settings_open = true;
        s.settings_page = Page::Appearance;
    }),
    ("settings-appearance-dark", |s| {
        sample_scene(s, None);
        s.settings_open = true;
        s.settings_page = Page::Appearance;
        s.scheme = Scheme::Dark;
    }),
    ("settings-shortcuts", |s| {
        sample_scene(s, None);
        s.settings_open = true;
        s.settings_page = Page::Shortcuts;
    }),
    ("settings-accounts", |s| {
        sample_scene(s, None);
        s.settings_open = true;
        s.settings_page = Page::Accounts;
        s.openai = Account::Missing;
    }),
    ("settings-signed-in", |s| {
        sample_scene(s, None);
        s.settings_open = true;
        s.settings_page = Page::Accounts;
        s.openai = Account::Stored("oauth".into());
    }),
    ("stopping", |s| { sample_scene(s, None); s.stopping.insert(sandbox::samples()[0].name.clone()); }),
    ("stop-failed", |s| { sample_scene(s, None); s.stop_failed = Some((sandbox::samples()[0].name.clone(), "error: sandboxd is not running\n  try: sbx daemon start".into())); }),
    ("remove", |s| {
        sample_scene(s, Some("codex-pail"));
        s.removal = Some(remove::Removal::new(&sandbox::samples()[1]));
    }),
    ("remove-typed", |s| {
        sample_scene(s, Some("codex-pail"));
        let mut removal = remove::Removal::new(&sandbox::samples()[1]);
        removal.typed = TextEdit::new("codex-pail");
        s.removal = Some(removal);
    }),
    ("remove-failed", |s| {
        sample_scene(s, Some("codex-pail"));
        let mut removal = remove::Removal::new(&sandbox::samples()[1]);
        removal.typed = TextEdit::new("codex-pail");
        removal.error = Some("error: sandboxd is not running\n  try: sbx daemon start".into());
        s.removal = Some(removal);
    }),
    ("new-sandbox-signed-out", |s| { sample_scene(s, None); s.openai = Account::Missing; s.draft.open(); s.draft.choose("/Users/dev/code/site".into()) }),
    ("cli-missing", |s| s.cli = Cli::Missing),
    ("cli-failed", |s| s.cli = Cli::Failed { message: "error: sandboxd is not running\nRun `sbx daemon start` and try again.".into() }),
    ("list-loading", |s| s.cli = sample_ready()),
    ("list-empty", |s| { s.cli = sample_ready(); s.inventory = Inventory::Loaded(Vec::new()) }),
    ("refresh-failed", |s| { sample_scene(s, None); s.refresh_failed = Some("error: sandboxd is not running".into()) }),
    ("list-failed", |s| { s.cli = sample_ready(); s.inventory = Inventory::Failed("You are not signed in to Docker.\nRun `sbx login` and try again.".into()) }),

];

/// A CLI that answered, for snapshots and tests.
pub(super) fn sample_ready() -> Cli {
    Cli::Ready { path: "/opt/homebrew/bin/sbx".into(), version: "v0.55.0".into() }
}

/// The samples listed, with `selected` (or the first) selected.
pub(super) fn sample_scene(s: &mut State, selected: Option<&str>) {
    s.cli = sample_ready();
    listed(s, (s.listings.current(), Ok(sandbox::samples())));
    if let Some(name) = selected { s.selected = Some(name.into()) }
}
