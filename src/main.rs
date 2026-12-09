//! Pail, step 8: finds Docker's `sbx` CLI in the background, then lists your sandboxes with
//! `sbx ls` in a resizable sidebar, again whenever the window comes to the front or on ⌘R.
//! Selecting one shows its details in the floating card beside it. Until there's a sandbox to
//! show, the card says why: no CLI, still loading, none yet, or a failed command. New Sandbox
//! (⌘N) opens a form for the sandbox to create, with its name, folder and agent, and creates it.

#![forbid(unsafe_code)]

mod accounts;
mod detail;
mod inventory;
mod new_sandbox;
mod notice;
mod process;
mod remove;
mod rex;
mod sandbox;
mod sbx;
mod session;
mod settings;
mod setup;
mod shell;
mod shortcuts;
mod status;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use rune::machine::{Attempt, Seq};
use rune::{AppHandle, AppSpec, Chrome, Cx, El, FileDialogOptions, Icon, Key, KeyEvent, MenuItem, Mods, TextEdit, Tx, WakeKey, col, row, text};
use rune_kit::shell::{PaneState, Sidebar, SidebarRow, SplitView};
use rune_kit::{IconButton, IconButtonVariant, Kit};

use inventory::Inventory;
use accounts::Account;
use new_sandbox::{AGENT, Draft};
use rex::Rex;
use rune::prefs::Prefs;
use settings::{OpenIn, Page, Scheme};
use sandbox::Sandbox;
use sbx::Cli;

const SIDEBAR_DEFAULT: f32 = 240.0;
const SIDEBAR_MIN: f32 = 160.0;
const SIDEBAR_MAX: f32 = 420.0;
/// The detail card never gets narrower than this.
const DETAIL_MIN: f32 = 240.0;
/// Window background showing around the detail card.
const INSET: f32 = 8.0;
/// Rune's shell doesn't squeeze the sidebar for a narrow window, so the window itself can't get
/// narrower than the widest sidebar plus the narrowest card.
const MIN_WINDOW: (f32, f32) = (SIDEBAR_MAX + DETAIL_MIN + INSET, 400.0);

/// How often the list refreshes itself, in seconds: often while the window is in front, less
/// often behind other windows. `sbx ls` takes about 0.15 s.
const POLL_FRONT: f64 = 5.0;
const POLL_BEHIND: f64 = 30.0;
const POLL_WAKE: WakeKey = WakeKey::new(1);

/// How long Open in Terminal stays disabled after a press, so a double-click opens one window.
const OPEN_COOLDOWN: f64 = 2.0;
const OPEN_WAKE: WakeKey = WakeKey::new(2);
/// How soon after opening the list refreshes, to show a stopped sandbox starting, since Pail is
/// then behind Terminal and refreshing slowly.
const OPEN_REFRESH: f64 = 3.0;

/// Settings' icon: two sliders.
static SETTINGS_ICON: Icon = Icon {
    name: "pail-gear",
    view: 16.0,
    body: r#"<path d="M12.78 6.54 L14.43 6.52 L14.43 9.48 L12.78 9.46 L12.41 10.35 L13.6 11.5 L11.5 13.6 L10.35 12.41 L9.46 12.78 L9.48 14.43 L6.52 14.43 L6.54 12.78 L5.65 12.41 L4.5 13.6 L2.4 11.5 L3.59 10.35 L3.22 9.46 L1.57 9.48 L1.57 6.52 L3.22 6.54 L3.59 5.65 L2.4 4.5 L4.5 2.4 L5.65 3.59 L6.54 3.22 L6.52 1.57 L9.48 1.57 L9.46 3.22 L10.35 3.59 L11.5 2.4 L13.6 4.5 L12.41 5.65Z" stroke="currentColor" stroke-linejoin="round"/><circle cx="8" cy="8" r="2" stroke="currentColor"/>"#,
};

/// New Sandbox's icon: a pencil over an open square, as compose buttons draw it.
static NEW_ICON: Icon = Icon {
    name: "pail-new",
    view: 16.0,
    body: r#"<path d="M7.5 2.5H4A1.5 1.5 0 0 0 2.5 4v8A1.5 1.5 0 0 0 4 13.5h8a1.5 1.5 0 0 0 1.5-1.5V8.5" stroke="currentColor" stroke-linecap="round"/><path d="M11.9 2.1a1.3 1.3 0 0 1 1.9 1.9L8.4 9.4 6 10l.6-2.4z" stroke="currentColor" stroke-linejoin="round"/>"#,
};

/// The blocking `sbx` calls, run off the UI thread: the real ones, or stand-ins in tests.
#[derive(Clone, Copy)]
struct Backend {
    check: fn() -> Cli,
    list: fn(&Path) -> Result<Vec<Sandbox>, String>,
    /// The CLI, the new sandbox's name, its agent and its folder.
    create: fn(&Path, &str, &str, &Path) -> Result<(), String>,
    /// `sbx stop`.
    stop: fn(&Path, &str) -> Result<(), String>,
    /// `sbx rm`.
    remove: fn(&Path, &str) -> Result<(), String>,
    /// How the OpenAI account every sandbox uses is stored, if it is.
    openai: fn(&Path) -> Result<Option<String>, String>,
    /// Saves an OpenAI API key for every sandbox.
    save_key: fn(&Path, &str) -> Result<(), String>,
    /// Removes the OpenAI account.
    remove_account: fn(&Path) -> Result<(), String>,
    /// Rex, when it's installed.
    find_rex: fn() -> Option<Rex>,
    /// Closes a stopped sandbox's Rex session, by its ID, once its tabs have closed.
    close_rex_session: fn(&Path, &str) -> Result<(), String>,
    /// Where settings are kept.
    prefs: fn() -> Prefs,
}

const SBX: Backend = Backend {
    check: sbx::check,
    list: sbx::list,
    create: sbx::create,
    stop: sbx::stop,
    remove: sbx::remove,
    openai: sbx::openai_account,
    save_key: sbx::save_openai_key,
    remove_account: sbx::remove_openai_account,
    find_rex: rex::find,
    close_rex_session: rex::close_if_empty,
    prefs: || Prefs::open(settings::PREFS_ID),
};

struct State {
    /// Kept in points, so resizing the window leaves the sidebar's width alone.
    sidebar: PaneState,
    /// By name, so a selection can outlive a refresh of the list.
    selected: Option<String>,
    cli: Cli,
    inventory: Inventory,
    /// Fences background answers: only the latest check's or listing's answer lands, so a slow
    /// older `sbx ls` can't overwrite a newer one.
    checks: Seq,
    listings: Seq,
    /// The latest listing hasn't answered yet, so a timed refresh waits instead of piling up.
    listing: bool,
    /// Whether the window is in front, which sets how often the list refreshes itself.
    focused: bool,
    /// When, on the window's clock, the list next refreshes itself.
    next_poll: f64,
    /// Why refreshing a list already showing failed. The list stays up meanwhile.
    refresh_failed: Option<String>,
    /// Open in Terminal was just pressed: disabled until this time on the window's clock.
    opening_until: Option<f64>,
    /// The sandbox the last Open in Terminal failed for, and why.
    open_failed: Option<(String, String)>,
    /// Sandboxes `sbx stop` is stopping.
    stopping: BTreeSet<String>,
    /// The sandbox whose last stop failed, and why.
    stop_failed: Option<(String, String)>,
    /// The Rex session each sandbox's agent was opened in since launch, by sandbox name. Stop closes
    /// only these: a session Pail didn't open, though it has the sandbox's name, isn't Pail's.
    rex_sessions: BTreeMap<String, String>,
    /// Remove's confirmation, while it's up.
    removal: Option<remove::Removal>,
    /// A sandbox `sbx create` just made. The form stays up until a listing started after the create
    /// answers, then it's selected.
    created: Option<String>,
    /// Where Open in Terminal writes its scripts.
    scripts: PathBuf,
    /// Pail's saved settings.
    prefs: Prefs,
    /// Which app Open uses, as chosen in Settings.
    open_in: OpenIn,
    /// Rex, when it's installed.
    rex: Option<Rex>,
    /// The Settings dialog is showing.
    settings_open: bool,
    /// The page Settings shows, kept while Pail runs.
    settings_page: Page,
    /// Light, dark or as macOS is.
    scheme: Scheme,
    /// The OpenAI account every sandbox's Codex signs in with, as sbx last reported it.
    openai: Account,
    account_checks: Seq,
    /// The API key being typed in Settings, while it is. Dropped once it's handed to sbx.
    key_entry: Option<TextEdit>,
    /// Saving or removing the account is under way.
    account_busy: bool,
    account_error: Option<String>,
    /// The New Sandbox form, shown as a dialog while open.
    draft: Draft,
    backend: Backend,
    /// Brings background answers back to the UI thread.
    handle: AppHandle<State>,
}

/// The sandboxes to list: none until `sbx ls` answers.
fn rows(s: &State) -> &[Sandbox] {
    s.inventory.sandboxes()
}

/// Runs `work` on a task thread and applies its answer with `apply` back on the UI thread.
fn in_background<T: Send + 'static>(s: &State, name: &str, work: impl FnOnce() -> T + Send + 'static, apply: fn(&mut State, T, &mut Tx)) -> Result<(), String> {
    let handle = s.handle.clone();
    rune::task::spawn(name, move || {
        let answer = work();
        handle.update(move |s, tx| apply(s, answer, tx));
    })
    .map_err(|e| format!("Couldn't start a background task: {e}"))
}

/// ⌘R, Retry and the window coming to the front: list again, or look for the CLI again when it
/// wasn't ready, so installing it in Terminal and switching back is enough. A list that's failing
/// looks for it again too, in case sbx moved; the list showing stays up meanwhile. Nothing while a
/// check runs.
fn refresh(s: &mut State) {
    let failing = s.refresh_failed.is_some() || matches!(s.inventory, Inventory::Failed(_));
    match s.cli {
        Cli::Checking => {}
        Cli::Ready { .. } if failing => recheck(s),
        Cli::Ready { .. } => start_list(s),
        Cli::Missing | Cli::Failed { .. } => start_check(s),
    }
}

/// Looks for the CLI again without clearing what's showing; the answer lists again.
fn recheck(s: &mut State) {
    let (check, attempt) = (s.backend.check, s.checks.next());
    if let Err(message) = in_background(s, "sbx version", move || (attempt, check()), |s, answer, _| checked(s, answer)) {
        s.refresh_failed = Some(message);
    }
}

/// Looks for the CLI again, showing Checking until it answers, then lists the sandboxes.
fn start_check(s: &mut State) {
    s.cli = Cli::Checking;
    s.inventory = Inventory::Loading;
    s.refresh_failed = None;
    // Drop any listing still out from before.
    s.listings.next();
    s.listing = false;
    let (check, attempt) = (s.backend.check, s.checks.next());
    if let Err(message) = in_background(s, "sbx version", move || (attempt, check()), |s, answer, _| checked(s, answer)) {
        s.cli = Cli::Failed { message };
    }
}

fn checked(s: &mut State, (attempt, cli): (Attempt, Cli)) {
    if attempt != s.checks.current() { return }
    s.cli = cli;
    start_list(s);
    start_account_check(s);
}

/// Asks sbx how the OpenAI account is stored. What's showing stays until the answer. Without a
/// working sbx there's no asking, which Settings says.
fn start_account_check(s: &mut State) {
    let path = match &s.cli {
        Cli::Ready { path, .. } => path.clone(),
        Cli::Checking => return,
        Cli::Missing | Cli::Failed { .. } => {
            s.account_checks.next();
            s.openai = Account::NoCli;
            return;
        }
    };
    let (openai, attempt) = (s.backend.openai, s.account_checks.next());
    let started = in_background(s, "sbx secret ls", move || (attempt, openai(&path)), |s, (attempt, answer), _| {
        if attempt == s.account_checks.current() { s.openai = Account::from_answer(answer) }
    });
    if let Err(message) = started {
        s.openai = Account::Failed(message);
    }
}

/// Use API Key…: shows the key field, focused.
fn use_key(s: &mut State, tx: &mut Tx) {
    s.key_entry = Some(TextEdit::default());
    s.account_error = None;
    tx.focus("account-key", false);
}

fn cancel_key(s: &mut State) {
    s.key_entry = None;
}

/// Save: hands the typed key to sbx and forgets it.
fn save_key(s: &mut State, _: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else { return };
    let key = s.key_entry.as_ref().map(|k| k.text.trim().to_owned()).unwrap_or_default();
    if key.is_empty() || s.account_busy { return }
    let (save, path) = (s.backend.save_key, path.clone());
    s.key_entry = None;
    account_change(s, "sbx secret set", move || save(&path, &key));
}

/// Remove: removes the OpenAI account from sbx.
fn remove_account(s: &mut State, _: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else { return };
    if s.account_busy { return }
    let (remove, path) = (s.backend.remove_account, path.clone());
    account_change(s, "sbx secret rm", move || remove(&path));
}

/// Runs a change to the account in the background, then checks it again.
fn account_change(s: &mut State, name: &str, work: impl FnOnce() -> Result<(), String> + Send + 'static) {
    s.account_busy = true;
    s.account_error = None;
    let started = in_background(s, name, work, |s, answer, _| {
        s.account_busy = false;
        s.account_error = answer.err();
        start_account_check(s);
    });
    if let Err(message) = started {
        s.account_busy = false;
        s.account_error = Some(message);
    }
}

/// Sign in with ChatGPT: runs sbx's sign-in in Terminal or Rex. Coming back to Pail checks again.
fn sign_in(s: &mut State, tx: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else { return };
    let job = accounts::sign_in_job(path);
    launch(s, job, tx);
}

/// Asks `sbx ls` for the sandboxes, once the CLI is ready. A list already showing stays up until
/// the answer replaces it.
fn start_list(s: &mut State) {
    let Cli::Ready { path, .. } = &s.cli else { return };
    let (list, path, attempt) = (s.backend.list, path.clone(), s.listings.next());
    if !matches!(s.inventory, Inventory::Loaded(_)) {
        s.inventory = Inventory::Loading;
    }
    s.listing = true;
    let started = in_background(s, "sbx ls", move || (attempt, list(&path)), |s, answer, tx| {
        if listed(s, answer) && let Some(name) = finish_create(s) { tx.scroll_into_view(name) }
    });
    if let Err(message) = started {
        listed(s, (attempt, Err(message)));
        finish_create(s);
    }
}

/// Applies the latest listing. The selection stays while its sandbox is listed and clears when it
/// goes. The first list to arrive selects its first sandbox. A failure replaces only a list that
/// isn't showing yet; one already up stays, with a note in the sidebar. False for an answer a newer
/// listing has replaced, which is dropped.
fn listed(s: &mut State, (attempt, answer): (Attempt, Result<Vec<Sandbox>, String>)) -> bool {
    if attempt != s.listings.current() { return false }
    s.listing = false;
    let first = !matches!(s.inventory, Inventory::Loaded(_));
    s.inventory = match answer {
        Ok(list) => Inventory::Loaded(list),
        Err(message) if !first => {
            s.refresh_failed = Some(message);
            return true;
        }
        Err(message) => Inventory::Failed(message),
    };
    s.refresh_failed = None;
    let rows = s.inventory.sandboxes();
    s.selected = match s.selected.take() {
        Some(name) if rows.iter().any(|r| r.name == name) => Some(name),
        None if first => rows.first().map(|r| r.name.clone()),
        _ => None,
    };
    true
}

/// Refreshes the list on a timer, also while Pail is behind other windows, so changes made in
/// Terminal or by `sbx` itself (such as a new sandbox stopping) show up on their own.
fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let reopened = s.opening_until.is_some_and(|until| clock >= until);
    if reopened { s.opening_until = None }
    if !matches!(s.cli, Cli::Ready { .. }) { return reopened }
    let due = clock >= s.next_poll;
    if due {
        s.next_poll = clock + if s.focused { POLL_FRONT } else { POLL_BEHIND };
        if !s.listing { start_list(s) }
    }
    tx.wake_after_key(POLL_WAKE, std::time::Duration::from_secs_f64(s.next_poll - clock));
    due || reopened
}

/// The window coming to the front refreshes at once, then often; going behind slows refreshing
/// after the one already due.
fn focus_changed(s: &mut State, focused: bool, tx: &mut Tx) {
    s.focused = focused;
    if focused {
        refresh(s);
        s.next_poll = tx.clock() + POLL_FRONT;
        // Back from signing in, say.
        if s.settings_open || !matches!(s.openai, Account::Stored(_)) { start_account_check(s) }
    }
}

/// The app Open uses: the one chosen in Settings, or Terminal when that's Rex and Rex has gone.
fn open_in(s: &State) -> OpenIn {
    if s.rex.is_some() { s.open_in } else { OpenIn::Terminal }
}

/// The selected sandbox, while it's listed.
fn selected(s: &State) -> Option<&Sandbox> {
    s.selected.as_deref().and_then(|name| rows(s).iter().find(|r| r.name == name))
}

/// Open: opens the selected sandbox's agent in Terminal or Rex. Not while it's stopping.
fn open_session(s: &mut State, tx: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else { return };
    let Some(sandbox) = selected(s) else { return };
    // Not while it stops, or while Remove asks about it: ⌘O comes from the menu bar, past dialogs.
    if s.stopping.contains(&sandbox.name) || s.removal.is_some() { return }
    let job = session::Job::agent(path, sandbox);
    launch(s, job, tx);
}

/// Runs `job` in the app chosen in Settings, off the UI thread, then brings that app to the
/// front. Pressing again within [`OPEN_COOLDOWN`] seconds does nothing. A failure is kept under
/// the job's title, which for an agent is its sandbox's name.
fn launch(s: &mut State, job: session::Job, tx: &mut Tx) {
    if s.opening_until.is_some() { return }
    let (dir, rex, app) = (s.scripts.clone(), s.rex.clone(), open_in(s));
    let until = tx.clock() + OPEN_COOLDOWN;
    s.opening_until = Some(until);
    s.open_failed = None;
    tx.wake_after_key(OPEN_WAKE, std::time::Duration::from_secs_f64(OPEN_COOLDOWN));
    let title = job.title.clone();
    // Each way ends with something for macOS to open: Terminal's script, or Rex itself.
    let work = move || {
        let opened = match (app, rex) {
            (OpenIn::Rex, Some(rex)) => rex::open(&rex.cli, &job).map(|session| (rex.app, Some(session)))
                .map_err(|e| format!("Rex didn't open the session: {e}")),
            _ => session::write(&dir, &job).map(|script| (script, None))
                .map_err(|e| format!("Couldn't write the script for Terminal: {e}")),
        };
        (job.title, opened)
    };
    if let Err(message) = in_background(s, "open session", work, opened) {
        s.open_failed = Some((title, message));
    }
}

/// What opening came back with: the job's title, and what for macOS to open with the Rex session
/// it went into, if it did.
type Opened = (String, Result<(PathBuf, Option<String>), String>);

fn opened(s: &mut State, (name, opened): Opened, tx: &mut Tx) {
    let opened = opened.and_then(|(path, session)| {
        tx.open_path(&path).map(|()| session).map_err(|e| format!("Couldn't open {}: {e:?}", path.display()))
    });
    match opened {
        Ok(session) => {
            if let Some(session) = session { s.rex_sessions.insert(name, session); }
            s.next_poll = s.next_poll.min(tx.clock() + OPEN_REFRESH);
        }
        Err(message) => s.open_failed = Some((name, message)),
    }
}

/// Stop: runs `sbx stop` for the selected sandbox, when it's running, then lists the sandboxes
/// again so it shows as sbx sees it. Pressing again while it stops does nothing. Stopping ends the
/// agents' tabs but Rex keeps their session, so the session Pail opened the sandbox in closes too
/// once it's empty, still as part of stopping, so Open can't add a tab to it as it goes.
fn stop_sandbox(s: &mut State, _: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else { return };
    let Some(sandbox) = selected(s) else { return };
    if sandbox.status != "running" || s.stopping.contains(&sandbox.name) { return }
    let (stop, path, name) = (s.backend.stop, path.clone(), sandbox.name.clone());
    let close = s.rex.as_ref().zip(s.rex_sessions.get(&name))
        .map(|(rex, session)| (s.backend.close_rex_session, rex.cli.clone(), session.clone()));
    s.stopping.insert(name.clone());
    s.stop_failed = None;
    let work = {
        let name = name.clone();
        move || {
            let stopped = stop(&path, &name);
            if let (Ok(()), Some((close, cli, session))) = (&stopped, close)
                && let Err(message) = close(&cli, &session) {
                eprintln!("pail: couldn't close the stopped sandbox's Rex session: {message}");
            }
            (name, stopped)
        }
    };
    if let Err(message) = in_background(s, "sbx stop", work, stopped) {
        s.stopping.remove(&name);
        s.stop_failed = Some((name, message));
    }
}

/// What a Stop came back with: the sandbox, and whether `sbx stop` stopped it.
type Stopped = (String, Result<(), String>);

/// Shows a stopped sandbox as stopped, as sbx just said, or why it didn't stop, then lists again
/// for the rest. The listing starts now, so it's newer than any still out, which it replaces.
fn stopped(s: &mut State, (name, stopped): Stopped, _: &mut Tx) {
    s.stopping.remove(&name);
    match stopped {
        Ok(()) => {
            s.rex_sessions.remove(&name);
            if let Inventory::Loaded(list) = &mut s.inventory
                && let Some(sandbox) = list.iter_mut().find(|sb| sb.name == name) {
                sandbox.status = "stopped".into();
            }
        }
        Err(message) => s.stop_failed = Some((name, message)),
    }
    start_list(s);
}

/// Remove…: asks to confirm removing the selected sandbox, when it's stopped. Not over another
/// dialog.
fn ask_remove(s: &mut State, tx: &mut Tx) {
    if !matches!(s.cli, Cli::Ready { .. }) || s.draft.is_open() || s.settings_open || s.removal.is_some() { return }
    let Some(sandbox) = selected(s).filter(|sb| sb.status == "stopped") else { return };
    s.removal = Some(remove::Removal::new(sandbox));
    tx.focus("remove-name", false);
}

/// Cancel, Esc or a click outside, except while `sbx rm` runs.
fn cancel_remove(s: &mut State) {
    if s.removal.as_ref().is_some_and(|r| !r.removing) { s.removal = None }
}

/// Remove, once the sandbox's name is typed: runs `sbx rm` for it. Pressing again while it runs
/// does nothing.
fn remove_sandbox(s: &mut State, _: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else { return };
    let (remove, path) = (s.backend.remove, path.clone());
    let Some(removal) = s.removal.as_mut().filter(|r| r.confirmed()) else { return };
    removal.removing = true;
    removal.error = None;
    let name = removal.name.clone();
    if let Err(message) = in_background(s, "sbx rm", move || { let removed = remove(&path, &name); (name, removed) }, removed)
        && let Some(removal) = s.removal.as_mut() {
        removal.removing = false;
        removal.error = Some(message);
    }
}

/// A removed sandbox leaves the list at once, as sbx just said, and the dialog closes. A failure
/// keeps the dialog, saying why. Either way the list refreshes, newer than any listing still out.
fn removed(s: &mut State, (name, removed): (String, Result<(), String>), _: &mut Tx) {
    match removed {
        Ok(()) => {
            s.removal = None;
            s.rex_sessions.remove(&name);
            if let Inventory::Loaded(list) = &mut s.inventory { list.retain(|sb| sb.name != name) }
            if s.selected.as_deref() == Some(name.as_str()) { s.selected = None }
        }
        Err(message) => if let Some(removal) = s.removal.as_mut() {
            removal.removing = false;
            removal.error = Some(message);
        },
    }
    start_list(s);
}

/// Settings… (⌘,), and the button in the sidebar's footer. Not over the New Sandbox form.
fn open_settings(s: &mut State, _: &mut Tx) {
    if s.draft.is_open() || s.removal.is_some() { return }
    s.settings_open = true;
    start_account_check(s);
}

fn close_settings(s: &mut State) {
    s.settings_open = false;
    s.key_entry = None;
    s.account_error = None;
}

/// A page in Settings' sidebar. A key typed on Accounts doesn't outlast leaving it.
fn settings_page(s: &mut State, page: Page) {
    s.settings_page = page;
    if page != Page::Accounts { s.key_entry = None }
}

/// Appearance: Pail's colours change at once, and the window's title bar with them.
fn pick_scheme(s: &mut State, scheme: Scheme) {
    s.scheme = scheme;
    scheme.save(&mut s.prefs);
    s.handle.set_color_scheme(scheme.native());
}

fn pick_open_in(s: &mut State, choice: OpenIn) {
    s.open_in = choice;
    choice.save(&mut s.prefs);
}

/// New Sandbox: opens the form, with the name field focused. Not again while it's open: ⌘N comes
/// from the menu bar, past the dialog, and a new form would lose track of a create under way.
fn new_sandbox(s: &mut State, tx: &mut Tx) {
    if !matches!(s.cli, Cli::Ready { .. }) || s.settings_open || s.draft.is_open() || s.removal.is_some() { return }
    s.draft.open();
    tx.focus("new-name", false);
}

/// Create: runs `sbx create` for the form, then lists the sandboxes so the new one can be
/// selected. Does nothing while the form is incomplete or already creating, so a double-click
/// creates once.
fn create(s: &mut State, _: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else { return };
    let Some((name, folder)) = s.draft.to_create(rows(s)) else { return };
    let (create, path) = (s.backend.create, path.clone());
    s.draft.creating = true;
    s.draft.error = None;
    let work = move || {
        let made = create(&path, &name, AGENT, &folder);
        (name, made)
    };
    if let Err(message) = in_background(s, "sbx create", work, created) {
        s.draft.creating = false;
        s.draft.error = Some(message);
    }
}

/// What a Create came back with: the name it tried, and whether `sbx create` made it.
type Created = (String, Result<(), String>);

/// A created sandbox is listed: a listing starts now, newer than any still out, and its answer
/// closes the form and selects the sandbox ([`finish_create`]). A failure keeps the form for
/// another try, and lists again, so a sandbox made elsewhere under that name shows as taken.
fn created(s: &mut State, (name, made): Created, tx: &mut Tx) {
    match made {
        Ok(()) => s.created = Some(name),
        Err(message) => {
            s.draft.creating = false;
            s.draft.error = Some(message);
            tx.focus("new-name", false);
        }
    }
    start_list(s);
}

/// After the listing that follows a create: closes the form and selects the new sandbox, returning
/// its name to scroll to.
fn finish_create(s: &mut State) -> Option<String> {
    let name = s.created.take()?;
    s.draft.creating = false;
    s.draft.close();
    s.selected = Some(name.clone());
    Some(name)
}

/// The native folder picker, starting beside the folder already chosen, if any. Cancelling it
/// leaves the form as it was.
fn choose_folder(s: &mut State, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Choose a Folder for the New Sandbox".into(),
        directory: s.draft.folder.as_deref().and_then(Path::parent).map(Path::to_path_buf),
        ..FileDialogOptions::new()
    };
    tx.open_folder(options, |s: &mut State, answer, _| match answer {
        Ok(Some(folder)) => s.draft.choose(folder),
        Ok(None) => {}
        Err(e) => eprintln!("pail: the folder picker failed: {}", e.0),
    });
}

/// Moves the selection `by` rows, stopping at the ends, or selects the first row when none is,
/// and scrolls it into view. False when there are no rows to move through.
fn step_selection(s: &mut State, by: isize, tx: &mut Tx) -> bool {
    let rows = rows(s);
    if rows.is_empty() { return false }
    let at = s.selected.as_deref().and_then(|name| rows.iter().position(|r| r.name == name));
    let next = match at {
        Some(i) => i.saturating_add_signed(by).min(rows.len() - 1),
        None => 0,
    };
    let name = rows[next].name.clone();
    tx.scroll_into_view(name.clone());
    s.selected = Some(name);
    true
}

/// While the list has focus it moves the selection itself; this covers the arrows before
/// anything has focus, such as right after launch.
fn on_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if ev.mods != Mods::default() || s.settings_open || s.removal.is_some() { return false }
    // Esc closes the form, also from its name field.
    if s.draft.is_open() {
        // Not while creating: `Draft::close` waits for `sbx create`.
        if ev.key == Key::Escape { s.draft.close() }
        return ev.key == Key::Escape;
    }

    if tx.focused().is_some() { return false }
    match ev.key {
        Key::Up => step_selection(s, -1, tx),
        Key::Down => step_selection(s, 1, tx),
        _ => false,
    }
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let k = Kit::neutral(s.scheme.dark(cx.system_dark()));
    let mut sidebar = rows(s).iter().fold(Sidebar::new().label("Sandboxes"), |list, sb| {
        let name = sb.name.clone();
        let select = name.clone();
        let shown = if s.stopping.contains(&name) { "stopping" } else { sb.status.as_str() };
        let row = SidebarRow::new(name.clone())
            .trailing(status::badge(shown, &k))
            .selected(s.selected.as_deref() == Some(name.as_str()))
            .on_select(move |s: &mut State, _: &mut Tx| {
                s.selected = Some(select.clone());
                s.draft.close();
            });
        list.child(row.build(&k).key(name))
    });
    let mut layer = Vec::new();
    let card = match &s.cli {
        Cli::Ready { version, .. } => {
            sidebar = sidebar
                .header(row().w_full().pl(8.0).center_y()
                    .child(text("Sandboxes").font(k.ty.small_medium).color(k.c.text_faint).grow(1.0))
                    .child(IconButton::new(&NEW_ICON).variant(IconButtonVariant::Ghost).label("New Sandbox").help("New Sandbox (⌘N)")
                        .on_press_tx(new_sandbox).build(&k).key("new-sandbox-button")))
                .footer(row().w_full().gap(8.0).center_y()
                    .child(col().gap(2.0).grow(1.0)
                        .children(s.refresh_failed.as_ref().map(|message| {
                            text("Couldn't refresh").key("refresh-failed").font(k.ty.small).color(k.c.warning.fg).help(message.clone())
                        }))
                        .child(text(format!("sbx {version}")).key("cli-version").font(k.ty.small).color(k.c.text_faint)))
                    .child(IconButton::new(&SETTINGS_ICON).variant(IconButtonVariant::Ghost).label("Settings").help("Settings (⌘,)")
                        .on_press_tx(open_settings).build(&k).key("settings-button")));
            if let Some(removal) = &s.removal {
                remove::dialog(removal, &k, &mut layer, remove::Actions { access: |s: &mut State| s.removal.as_mut(), cancel: cancel_remove, remove: remove_sandbox });
            }
            new_sandbox::dialog(&s.draft, rows(s), s.openai == Account::Missing, &k, &mut layer,
                new_sandbox::Actions { access: |s: &mut State| &mut s.draft, choose: choose_folder, create });
            match rows(s) {
                [] => inventory::view(&s.inventory, &k, |s: &mut State, _: &mut Tx| refresh(s)),
                rows => {
                    let sandbox = s.selected.as_deref().and_then(|name| rows.iter().find(|r| r.name == name));
                    let failed = |failed: &Option<(String, String)>| failed.as_ref().filter(|(name, _)| s.selected.as_ref() == Some(name)).map(|(_, why)| why.clone());
                    detail::view(sandbox, &k,
                        detail::Open { app: open_in(s).label(), opening: s.opening_until.is_some(), error: failed(&s.open_failed), press: open_session },
                        detail::Stop { stopping: sandbox.is_some_and(|sb| s.stopping.contains(&sb.name)), error: failed(&s.stop_failed), press: stop_sandbox, remove: ask_remove })
                }
            }
        }
        cli => setup::view(cli, &k, |s: &mut State, _: &mut Tx| start_check(s)),
    };
    if s.settings_open {
        let sign_in_failed = s.open_failed.as_ref().filter(|(title, _)| title == accounts::SIGN_IN_TITLE).map(|(_, why)| why.clone());
        let section = accounts::section(accounts::Section {
            account: s.openai.clone(),
            key: s.key_entry.clone(),
            busy: s.account_busy,
            error: s.account_error.clone().or(sign_in_failed),
            app: open_in(s).label(),
            sign_in,
            use_key,
            key_edit: |s: &mut State| s.key_entry.get_or_insert_with(TextEdit::default),
            save_key,
            cancel_key,
            remove: remove_account,
        }, &k);
        settings::dialog(settings::View {
            page: s.settings_page,
            chosen: open_in(s),
            rex_installed: s.rex.is_some(),
            scheme: s.scheme,
            pick_scheme,
            go: settings_page,
            pick: pick_open_in,
            close: close_settings,
        }, section, &k, &mut layer);
    }
    let window = SplitView::new(card)
        .sidebar(&s.sidebar, |s: &mut State| &mut s.sidebar, sidebar.build(&k))
        .titlebar_inset(cx.titlebar_inset())
        .frame_inset(INSET)
        .toolbar_in_panel()
        .build(&k);
    rune_kit::root(window, layer)
}

/// The whole app, shared by `main` and the headless tests so both run the same spec.
fn app() -> rune::App<State> {
    app_with(SBX)
}

/// The app with `backend` standing in for `sbx`.
fn app_with(backend: Backend) -> rune::App<State> {
    let spec = AppSpec {
        min_size: Some(MIN_WINDOW),
        on_key: Some(on_key),
        poll: Some(poll),
        // Starting states for headless snapshots: `cargo run -- --snap out.png --scene ready`.
        scenes: &[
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
        ],
        // `App::init` below builds the state, since it needs the app's handle.
        ..AppSpec::new("Pail", (900.0, 600.0), || unreachable!("App::init builds the state"), view)
    };
    // Content runs under the title bar; the traffic lights sit in the sidebar's top-left corner.
    let chrome = Chrome { full_size_content: true, traffic_lights: Some((16.0, 25.0)), drag_regions: true };
    let app = rune::App::new(spec).chrome(chrome);
    let (handle, ready) = (app.handle(), app.handle());
    app.init(move || {
        let (prefs, rex) = ((backend.prefs)(), (backend.find_rex)());
        let scheme = Scheme::saved(&prefs);
        handle.set_color_scheme(scheme.native());
        State {
            sidebar: PaneState::new(SIDEBAR_DEFAULT).range(SIDEBAR_MIN, SIDEBAR_MAX),
            selected: None,
            cli: Cli::Checking,
            inventory: Inventory::Loading,
            checks: Seq::default(),
            listings: Seq::default(),
            listing: false,
            focused: true,
            next_poll: 0.0,
            refresh_failed: None,
            opening_until: None,
            open_failed: None,
            stopping: BTreeSet::new(),
            stop_failed: None,
            rex_sessions: BTreeMap::new(),
            created: None,
            removal: None,
            scripts: session::scripts_dir(),
            open_in: OpenIn::saved(&prefs, rex.is_some()),
            prefs,
            rex,
            settings_open: false,
            settings_page: Page::default(),
            scheme,
            openai: Account::Checking,
            account_checks: Seq::default(),
            key_entry: None,
            account_busy: false,
            account_error: None,
            draft: Draft::default(),
            backend,
            handle,
        }
    })
    // The first check starts once the window is up, so launch never waits on it.
    .on_ready(move |_| ready.update(|s, _| start_check(s)))
    .on_focus(focus_changed)
    .menu_item(MenuItem::new("New Sandbox…", new_sandbox).id("new-sandbox").menu("File")
        .key_equivalent(shortcuts::parse(shortcuts::NEW_SANDBOX)))
    .menu_item(MenuItem::new("Settings…", open_settings).id("settings")
        .key_equivalent(shortcuts::parse(shortcuts::SETTINGS)))
    .menu_item(MenuItem::new("Open Session", open_session).id("open-session").menu("File")
        .key_equivalent(shortcuts::parse(shortcuts::OPEN_SESSION)))
    .menu_item(MenuItem::new("Stop Sandbox", stop_sandbox).id("stop-sandbox").menu("File"))
    // No ⌘⌫: as a menu shortcut it would take ⌘⌫ from text fields, this dialog's included.
    .menu_item(MenuItem::new("Remove Sandbox…", ask_remove).id("remove-sandbox").menu("File"))
    .menu_item(MenuItem::new("Refresh", |s, _| refresh(s)).id("refresh").menu("View")
        .key_equivalent(shortcuts::parse(shortcuts::REFRESH)))
}

/// A CLI that answered, for snapshots and tests.
fn sample_ready() -> Cli {
    Cli::Ready { path: "/opt/homebrew/bin/sbx".into(), version: "v0.55.0".into() }
}

/// The samples listed, with `selected` (or the first) selected.
fn sample_scene(s: &mut State, selected: Option<&str>) {
    s.cli = sample_ready();
    listed(s, (s.listings.current(), Ok(sandbox::samples())));
    if let Some(name) = selected { s.selected = Some(name.into()) }
}

fn main() {
    app().run();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::path::PathBuf;
    use std::sync::{Mutex, OnceLock};
    use std::thread::ThreadId;
    use std::time::Duration;

    const LONG_NAME: &str = "codex-docker-sandboxes-desktop-manager-experiment";

    fn samples() -> Vec<Sandbox> { sandbox::samples() }

    fn list_samples(_: &Path) -> Result<Vec<Sandbox>, String> { Ok(samples()) }

    fn create_ok(_: &Path, _: &str, _: &str, _: &Path) -> Result<(), String> { Ok(()) }

    /// The parts of a backend that never touch this Mac: no Rex, and settings kept in memory.
    fn offline() -> Backend {
        Backend {
            check: sample_ready,
            list: list_samples,
            create: create_ok,
            stop: |_, _| Ok(()),
            remove: |_, _| Ok(()),
            openai: |_| Ok(None),
            save_key: |_, _| Ok(()),
            remove_account: |_| Ok(()),
            find_rex: || None,
            close_rex_session: |_, _| Ok(()),
            prefs: Prefs::memory,
        }
    }

    fn loaded(s: &State) -> bool { matches!(s.inventory, Inventory::Loaded(_)) }

    /// The app once `sbx ls` has listed the samples, through the same background calls as a launch.
    fn runtime(size: (f32, f32)) -> Runtime<State> {
        let mut rt = launch(size, sample_ready);
        wait_until(&mut rt, loaded);
        assert_eq!(rt.state.inventory.sandboxes()[0].name, LONG_NAME);
        rt
    }

    /// The app just launched, with `check` standing in for finding the CLI and the samples listed.
    fn launch(size: (f32, f32), check: fn() -> Cli) -> Runtime<State> {
        launch_with(size, Backend { check, list: list_samples, create: create_ok, ..offline() })
    }

    fn launch_with(size: (f32, f32), backend: Backend) -> Runtime<State> {
        let mut rt = app_with(backend).headless_runtime_with_on_ready(size, Env { system_dark: true, scale: 2.0 });
        rt.frame(0.0);
        rt
    }

    /// Runs frames until the background check's answer satisfies `done`.
    fn wait_for(rt: &mut Runtime<State>, done: impl Fn(&Cli) -> bool) {
        wait_until(rt, |s| done(&s.cli));
    }

    /// Runs frames until background answers leave the state satisfying `done`.
    fn wait_until(rt: &mut Runtime<State>, done: impl Fn(&State) -> bool) {
        let start = std::time::Instant::now();
        while !done(&rt.state) {
            assert!(start.elapsed() < Duration::from_secs(5), "still {:?} with {:?}", rt.state.cli, rt.state.inventory);
            std::thread::sleep(Duration::from_millis(2));
            rt.frame(1.0 / 60.0);
        }
        settle(rt);
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..90 { rt.frame(1.0 / 60.0); }
    }

    fn resize(rt: &mut Runtime<State>, size: (f32, f32)) {
        rt.set_viewport(size, 2.0);
        settle(rt);
    }

    fn rect(rt: &Runtime<State>, key: &str) -> [f32; 4] { rt.presented(key).unwrap().0 }

    /// The first text drawn by an element whose keys end with `keys` (`"setup/title"`), ignoring
    /// the unkeyed elements between them, which Rune's paths list as `#0`, `#1`, ...
    fn text_of(rt: &Runtime<State>, keys: &str) -> Option<String> {
        let want: Vec<&str> = keys.split('/').collect();
        rt.elements().into_iter()
            .filter(|e| e.path.split('/').filter(|seg| !seg.starts_with('#')).collect::<Vec<_>>().ends_with(&want))
            .find_map(|e| e.text)
    }

    fn press(rt: &mut Runtime<State>, key: Key) {
        rt.key(KeyEvent { key, mods: Mods::default() });
        settle(rt);
    }

    fn click(rt: &mut Runtime<State>, key: &str) {
        let (x, y) = rt.find(key).unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(rt);
    }

    /// The card shows `sb`'s name, workspaces and agent.
    fn assert_shows(rt: &Runtime<State>, sb: &Sandbox) {
        let workspaces = if sb.workspaces.is_empty() { "None".to_owned() } else { sb.workspaces.join("\n") };
        assert_eq!(rt.state.selected.as_deref(), Some(sb.name.as_str()));
        assert_eq!(text_of(rt, "detail-name"), Some(sb.name.clone()));
        assert_eq!(text_of(rt, "detail-workspace/value"), Some(workspaces));
        assert_eq!(text_of(rt, "detail-agent/value"), Some(sb.agent.clone()));
    }

    fn drag_divider(rt: &mut Runtime<State>, dx: f32) {
        let (x, y) = rt.find("sidebar-grip").unwrap();
        rt.pointer_down(x, y);
        for i in 1..=10 {
            rt.pointer_move(x + dx * i as f32 / 10.0, y);
            rt.frame(1.0 / 60.0);
        }
        rt.pointer_up(x + dx, y);
        settle(rt);
    }

    /// The detail card floats `INSET` points in from the window's top, right and bottom edges,
    /// and starts where the sidebar ends.
    fn assert_layout(rt: &Runtime<State>, (w, h): (f32, f32)) {
        let sidebar_w = rt.state.sidebar.width();
        let [x, y, cw, ch] = rect(rt, "main-pane");
        assert!((x - sidebar_w).abs() < 0.5, "card starts at the sidebar's edge: {x} vs {sidebar_w}");
        assert_eq!(y, INSET, "card is inset from the top");
        assert_eq!(x + cw, w - INSET, "card is inset from the right");
        assert_eq!(y + ch, h - INSET, "card is inset from the bottom");
        assert!(cw > 0.0, "card is visible in a {w}×{h} window");
    }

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
        assert_eq!(rt.state.sidebar.width(), SIDEBAR_MAX, "stops at the sidebar's maximum");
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
        assert_eq!(rect(&rt, "main-pane")[2], DETAIL_MIN, "the card keeps its minimum width");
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

        for (sidebar_max, name, status) in [(SIDEBAR_MAX, name_wide, status_wide), (SIDEBAR_MIN, rect(&rt, &format!("{LONG_NAME}/label")), rect(&rt, &format!("{LONG_NAME}/sandbox-status")))] {
            assert!(name[0] + name[2] <= status[0], "the name ends before the status starts");
            assert!(status[0] + status[2] <= sidebar_max, "the status is inside a {sidebar_max}-point sidebar");
        }
        assert_eq!(rect(&rt, &format!("{LONG_NAME}/sandbox-status"))[2], status_wide[2], "the status keeps its full width");
        assert!(rect(&rt, &format!("{LONG_NAME}/label"))[2] < name_wide[2], "the name gives up the space");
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
            assert!(x + w <= SIDEBAR_MIN, "{}'s status fits a {SIDEBAR_MIN}-point sidebar", sb.name);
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
        for _ in 0..20 { press(&mut rt, Key::Down); }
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
        assert_eq!(text_of(&rt, "detail-empty").as_deref(), Some("No sandbox selected"));
        press(&mut rt, Key::Down);
        assert_shows(&rt, &samples()[0]);
    }

    #[test]
    fn a_sidebar_dragged_shut_comes_back_from_the_toggle_button() {
        let mut rt = runtime((900.0, 600.0));
        drag_divider(&mut rt, -1000.0);
        assert!(!rt.state.sidebar.is_open(), "dragging well past the minimum closes the sidebar");

        let (x, y) = rt.find("sidebar-toggle").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        settle(&mut rt);
        assert!(rt.state.sidebar.is_open());
        assert_eq!(rt.state.sidebar.width(), SIDEBAR_MIN, "it reopens at the narrowest width it was dragged to");
        assert_layout(&rt, (900.0, 600.0));
    }

    #[test]
    fn the_check_runs_off_the_ui_thread_and_the_rows_appear_when_the_cli_answers() {
        static CHECKED_ON: OnceLock<ThreadId> = OnceLock::new();
        static GO: Mutex<()> = Mutex::new(());
        fn held_check() -> Cli {
            CHECKED_ON.set(std::thread::current().id()).unwrap();
            let _go = GO.lock().unwrap();
            sample_ready()
        }

        // Hold the check until the UI has shown that it's waiting.
        let hold = GO.lock().unwrap();
        let mut rt = launch((900.0, 600.0), held_check);
        settle(&mut rt);
        assert_eq!(rt.state.cli, Cli::Checking);
        assert_eq!(text_of(&rt, "setup/title").as_deref(), Some("Looking for Docker Sandboxes…"));
        assert!(rt.find(LONG_NAME).is_none(), "no rows before the CLI answers");
        press(&mut rt, Key::Down);
        assert_eq!(rt.state.selected, None, "arrows select nothing while there are no rows");

        drop(hold);
        wait_until(&mut rt, loaded);
        assert_ne!(CHECKED_ON.get(), Some(&std::thread::current().id()), "the check ran on another thread");
        assert_shows(&rt, &samples()[0]);
        assert_eq!(text_of(&rt, "cli-version").as_deref(), Some("sbx v0.55.0"));
    }

    #[test]
    fn a_missing_cli_shows_how_to_install_it_and_retry_finds_it() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn installed_after_first_look() -> Cli {
            if CALLS.fetch_add(1, Ordering::SeqCst) == 0 { Cli::Missing } else { sample_ready() }
        }

        let mut rt = launch((900.0, 600.0), installed_after_first_look);
        wait_for(&mut rt, |cli| *cli == Cli::Missing);
        assert_eq!(text_of(&rt, "setup/title").as_deref(), Some("Docker Sandboxes isn't installed"));
        assert_eq!(text_of(&rt, "setup/code").as_deref(), Some(sbx::INSTALL_COMMANDS));
        assert!(rt.find("setup-docs").is_some(), "links to the install guide");
        assert!(rt.find(LONG_NAME).is_none(), "no rows without the CLI");

        click(&mut rt, "setup-retry");
        wait_until(&mut rt, loaded);
        assert_eq!(CALLS.load(Ordering::SeqCst), 2);
        assert_shows(&rt, &samples()[0]);
    }

    #[test]
    fn a_failing_cli_shows_what_it_said_and_retry_asks_again() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn broken() -> Cli {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Cli::Failed { message: "error: sandboxd is not running".into() }
        }

        let mut rt = launch((900.0, 600.0), broken);
        wait_for(&mut rt, |cli| matches!(cli, Cli::Failed { .. }));
        assert_eq!(text_of(&rt, "setup/title").as_deref(), Some("Docker Sandboxes didn't respond"));
        assert_eq!(text_of(&rt, "setup/code").as_deref(), Some("error: sandboxd is not running"));

        click(&mut rt, "setup-retry");
        wait_for(&mut rt, |_| CALLS.load(Ordering::SeqCst) == 2);
        wait_for(&mut rt, |cli| matches!(cli, Cli::Failed { .. }));
        assert!(rt.find("setup-retry").is_some(), "Retry stays for another try");
    }

    #[test]
    fn a_long_error_scrolls_and_leaves_retry_in_the_card() {
        fn wordy() -> Cli {
            let line = "error: something went wrong in a way that takes a long sentence to explain properly";
            Cli::Failed { message: [line; 12].join("\n") }
        }
        let mut rt = launch(MIN_WINDOW, wordy);
        wait_for(&mut rt, |cli| matches!(cli, Cli::Failed { .. }));
        drag_divider(&mut rt, 1000.0);
        let [_, card_y, _, card_h] = rect(&rt, "main-pane");
        let [_, y, _, h] = rect(&rt, "setup-retry");
        assert!(y + h <= card_y + card_h, "Retry ends at {} inside a card ending at {}", y + h, card_y + card_h);
    }

    #[test]
    fn a_sandbox_created_with_the_cli_is_listed_with_its_details() {
        fn one(_: &Path) -> Result<Vec<Sandbox>, String> {
            Ok(vec![Sandbox { name: "opencode-learn".into(), status: "stopped".into(), agent: "opencode".into(), workspaces: vec!["/Users/dev/learn ai/starter".into()] }])
        }
        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list: one, create: create_ok, ..offline() });
        wait_until(&mut rt, loaded);
        assert!(rt.find("opencode-learn").is_some(), "its row is listed");
        assert_shows(&rt, &one(Path::new("/")).unwrap()[0]);
    }

    #[test]
    fn the_list_comes_from_the_sbx_that_answered_and_shows_loading_until_then() {
        static ASKED: Mutex<Option<PathBuf>> = Mutex::new(None);
        static GO: Mutex<()> = Mutex::new(());
        fn held_list(sbx: &Path) -> Result<Vec<Sandbox>, String> {
            *ASKED.lock().unwrap() = Some(sbx.to_owned());
            let _go = GO.lock().unwrap();
            Ok(samples())
        }

        let hold = GO.lock().unwrap();
        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list: held_list, create: create_ok, ..offline() });
        wait_for(&mut rt, |cli| matches!(cli, Cli::Ready { .. }));
        assert_eq!(rt.state.inventory, Inventory::Loading);
        assert_eq!(text_of(&rt, "inventory/title").as_deref(), Some("Loading sandboxes…"));
        assert!(rt.find(LONG_NAME).is_none(), "no rows until sbx ls answers");

        drop(hold);
        wait_until(&mut rt, loaded);
        assert_eq!(ASKED.lock().unwrap().as_deref(), Some(Path::new("/opt/homebrew/bin/sbx")));
        assert_shows(&rt, &samples()[0]);
    }

    #[test]
    fn no_sandboxes_says_so_and_can_check_again() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn none(_: &Path) -> Result<Vec<Sandbox>, String> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Ok(Vec::new())
        }

        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list: none, create: create_ok, ..offline() });
        wait_until(&mut rt, loaded);
        assert_eq!(text_of(&rt, "inventory/title").as_deref(), Some("No sandboxes yet"));
        assert_eq!(text_of(&rt, "detail-empty"), None, "not the nothing-selected card");
        assert_eq!(rt.state.selected, None);

        click(&mut rt, "inventory-reload");
        wait_until(&mut rt, |s| loaded(s) && CALLS.load(Ordering::SeqCst) == 2);
        assert_eq!(text_of(&rt, "inventory/title").as_deref(), Some("No sandboxes yet"));
    }

    #[test]
    fn a_failed_list_shows_what_sbx_said_and_retry_lists_again() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn signed_out_then_in(_: &Path) -> Result<Vec<Sandbox>, String> {
            match CALLS.fetch_add(1, Ordering::SeqCst) {
                0 => Err("You are not signed in. Run: sbx login".into()),
                _ => Ok(samples()),
            }
        }

        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list: signed_out_then_in, create: create_ok, ..offline() });
        wait_until(&mut rt, |s| matches!(s.inventory, Inventory::Failed(_)));
        assert_eq!(text_of(&rt, "inventory/title").as_deref(), Some("Couldn't list sandboxes"));
        assert_eq!(text_of(&rt, "inventory/code").as_deref(), Some("You are not signed in. Run: sbx login"));
        assert_eq!(text_of(&rt, "cli-version").as_deref(), Some("sbx v0.55.0"), "the CLI itself is fine");

        click(&mut rt, "inventory-reload");
        wait_until(&mut rt, loaded);
        assert_shows(&rt, &samples()[0]);
    }

    #[test]
    fn a_sandbox_with_two_workspaces_lists_both() {
        let mut rt = runtime((900.0, 600.0));
        click(&mut rt, "claude-api-server");
        assert_eq!(text_of(&rt, "detail-workspace/value").as_deref(), Some("/Users/dev/code/api-server\n/Users/dev/code/shared-protos"));
    }

    /// Brings the window to the front, as switching back to Pail does.
    fn focus_window(rt: &mut Runtime<State>) {
        rt.window_focus(false);
        rt.window_focus(true);
    }

    /// Lists again, as ⌘R (View ▸ Refresh) does, and waits for the answer.
    fn refresh_and_wait(rt: &mut Runtime<State>, done: impl Fn(&State) -> bool) {
        rt.update(|s, _| refresh(s));
        wait_until(rt, done);
    }

    /// The window's clock, which the headless runtime steps virtually.
    fn clock(rt: &mut Runtime<State>) -> f64 {
        let mut now = 0.0;
        rt.update(|_, tx| now = tx.clock());
        now
    }

    /// Runs frames until the clock reaches `until`, letting background answers land as it goes.
    fn step_to(rt: &mut Runtime<State>, until: f64) {
        while clock(rt) < until {
            rt.frame(0.05);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn status_of(s: &State, name: &str) -> Option<String> {
        s.inventory.sandboxes().iter().find(|r| r.name == name).map(|r| r.status.clone())
    }

    #[test]
    fn the_list_refreshes_itself_every_few_seconds_in_front() {
        static LISTED: Mutex<Vec<Sandbox>> = Mutex::new(Vec::new());
        fn current(_: &Path) -> Result<Vec<Sandbox>, String> { Ok(LISTED.lock().unwrap().clone()) }
        *LISTED.lock().unwrap() = samples();
        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list: current, create: create_ok, ..offline() });
        wait_until(&mut rt, loaded);

        LISTED.lock().unwrap()[0].status = "stopped".into();
        let due = rt.state.next_poll;
        step_to(&mut rt, due - 0.1);
        assert_eq!(status_of(&rt.state, LONG_NAME).as_deref(), Some("running"), "not before it's due");
        step_to(&mut rt, due + 0.1);
        wait_until(&mut rt, |s| status_of(s, LONG_NAME).as_deref() == Some("stopped"));
        assert!((rt.state.next_poll - due - POLL_FRONT).abs() < 0.2, "the next comes {POLL_FRONT} s later: {} after {due}", rt.state.next_poll);
        assert_shows(&rt, &LISTED.lock().unwrap()[0]);
    }

    #[test]
    fn behind_other_windows_it_refreshes_every_thirty_seconds() {
        static LISTED: Mutex<Vec<Sandbox>> = Mutex::new(Vec::new());
        fn current(_: &Path) -> Result<Vec<Sandbox>, String> { Ok(LISTED.lock().unwrap().clone()) }
        *LISTED.lock().unwrap() = samples();
        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list: current, create: create_ok, ..offline() });
        wait_until(&mut rt, loaded);

        rt.window_focus(false);
        let due = rt.state.next_poll;
        step_to(&mut rt, due + 0.1);
        wait_until(&mut rt, |s| !s.listing);
        let due = rt.state.next_poll;
        assert!(due - clock(&mut rt) > POLL_BEHIND - 2.0, "the one already due runs, then they slow down");

        LISTED.lock().unwrap()[1].status = "running".into();
        step_to(&mut rt, due - 0.5);
        assert_eq!(status_of(&rt.state, "codex-pail").as_deref(), Some("stopped"), "not before it's due");
        step_to(&mut rt, due + 0.1);
        wait_until(&mut rt, |s| status_of(s, "codex-pail").as_deref() == Some("running"));

        LISTED.lock().unwrap()[1].status = "stopped".into();
        rt.window_focus(true);
        wait_until(&mut rt, |s| status_of(s, "codex-pail").as_deref() == Some("stopped"));
        assert!(rt.state.next_poll - clock(&mut rt) <= POLL_FRONT, "coming to the front refreshes at once, then often");
    }

    #[test]
    fn a_slow_listing_isnt_asked_for_again_until_it_answers() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        static HOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        static GO: Mutex<()> = Mutex::new(());
        fn slow(_: &Path) -> Result<Vec<Sandbox>, String> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            if HOLD.load(Ordering::SeqCst) { drop(GO.lock()) }
            Ok(samples())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list: slow, create: create_ok, ..offline() });
        wait_until(&mut rt, loaded);

        let go = GO.lock().unwrap();
        HOLD.store(true, Ordering::SeqCst);
        let (before, now) = (CALLS.load(Ordering::SeqCst), clock(&mut rt));
        step_to(&mut rt, now + 4.0 * POLL_FRONT);
        assert_eq!(CALLS.load(Ordering::SeqCst), before + 1, "one listing out at a time");
        drop(go);
        wait_until(&mut rt, |s| !s.listing);
        assert!(loaded(&rt.state));
    }

    #[test]
    fn a_failed_refresh_keeps_the_list_and_says_so() {
        static FAIL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        fn flaky(_: &Path) -> Result<Vec<Sandbox>, String> {
            if FAIL.load(Ordering::SeqCst) { Err("error: sandboxd is not running".into()) } else { Ok(samples()) }
        }
        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list: flaky, create: create_ok, ..offline() });
        wait_until(&mut rt, loaded);
        click(&mut rt, &samples()[2].name);

        FAIL.store(true, Ordering::SeqCst);
        refresh_and_wait(&mut rt, |s| s.refresh_failed.is_some());
        assert_eq!(rt.state.inventory.sandboxes().len(), samples().len(), "the list stays up");
        assert_shows(&rt, &samples()[2]);
        assert_eq!(text_of(&rt, "refresh-failed").as_deref(), Some("Couldn't refresh"));

        FAIL.store(false, Ordering::SeqCst);
        refresh_and_wait(&mut rt, |s| s.refresh_failed.is_none());
        assert!(rt.find("refresh-failed").is_none());
        assert_shows(&rt, &samples()[2]);
    }

    #[test]
    fn a_sandbox_stopped_elsewhere_shows_stopped_when_the_window_comes_back() {
        static LISTED: Mutex<Vec<Sandbox>> = Mutex::new(Vec::new());
        fn current(_: &Path) -> Result<Vec<Sandbox>, String> { Ok(LISTED.lock().unwrap().clone()) }
        *LISTED.lock().unwrap() = samples();

        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list: current, create: create_ok, ..offline() });
        wait_until(&mut rt, loaded);
        assert_eq!(text_of(&rt, "detail-sandbox/sandbox-status").as_deref(), Some("Running"));

        LISTED.lock().unwrap()[0].status = "stopped".into();
        focus_window(&mut rt);
        wait_until(&mut rt, |s| s.inventory.sandboxes()[0].status == "stopped");
        assert_eq!(text_of(&rt, "detail-sandbox/sandbox-status").as_deref(), Some("Stopped"));
        assert_eq!(text_of(&rt, &format!("{LONG_NAME}/sandbox-status")).as_deref(), Some("Stopped"));
    }

    #[test]
    fn the_selection_survives_a_refresh_and_clears_when_its_sandbox_goes() {
        static LISTED: Mutex<Vec<Sandbox>> = Mutex::new(Vec::new());
        fn current(_: &Path) -> Result<Vec<Sandbox>, String> { Ok(LISTED.lock().unwrap().clone()) }
        *LISTED.lock().unwrap() = samples();
        let third = samples()[3].clone();

        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list: current, create: create_ok, ..offline() });
        wait_until(&mut rt, loaded);
        click(&mut rt, &third.name);
        LISTED.lock().unwrap().push(Sandbox { name: "new-from-terminal".into(), ..Sandbox::default() });
        refresh_and_wait(&mut rt, |s| s.inventory.sandboxes().len() == 8);
        assert_shows(&rt, &third);
        assert!(rt.find("new-from-terminal").is_some(), "a sandbox created elsewhere appears");

        LISTED.lock().unwrap().retain(|sb| sb.name != third.name);
        refresh_and_wait(&mut rt, |s| s.inventory.sandboxes().len() == 7);
        assert_eq!(rt.state.selected, None, "the removed sandbox isn't selected");
        assert!(rt.find(&third.name).is_none());
        assert_eq!(text_of(&rt, "detail-empty").as_deref(), Some("No sandbox selected"));

        refresh_and_wait(&mut rt, |s| s.inventory.sandboxes().len() == 7);
        assert_eq!(rt.state.selected, None, "a later refresh doesn't pick a sandbox for you");
    }

    #[test]
    fn a_slow_older_listing_never_replaces_a_newer_one() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        static HOLD_FIRST_REFRESH: Mutex<()> = Mutex::new(());
        static OLD_ANSWERED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        fn old_then_new(_: &Path) -> Result<Vec<Sandbox>, String> {
            let call = CALLS.fetch_add(1, Ordering::SeqCst);
            let named = |name: &str| Ok(vec![Sandbox { name: name.into(), ..Sandbox::default() }]);
            match call {
                0 => named("at-launch"),
                1 => {
                    drop(HOLD_FIRST_REFRESH.lock().unwrap());
                    OLD_ANSWERED.store(true, Ordering::SeqCst);
                    named("old")
                }
                2 => named("new"),
                // A timed refresh after this would cover for a late answer that landed.
                _ => Err("not now".into()),
            }
        }

        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list: old_then_new, create: create_ok, ..offline() });
        wait_until(&mut rt, loaded);
        let hold = HOLD_FIRST_REFRESH.lock().unwrap();
        rt.update(|s, _| refresh(s));
        wait_until(&mut rt, |_| CALLS.load(Ordering::SeqCst) == 2);
        assert!(rt.find("at-launch").is_some(), "the list stays up while a refresh runs");
        refresh_and_wait(&mut rt, |s| s.inventory.sandboxes()[0].name == "new");

        drop(hold);
        // The older answer is on its way once the listing returns; give it frames to land.
        wait_until(&mut rt, |_| OLD_ANSWERED.load(Ordering::SeqCst));
        assert_eq!(rt.state.inventory.sandboxes()[0].name, "new", "the older answer arrived later and was dropped");
    }

    #[test]
    fn only_the_latest_listing_lands_whatever_order_they_answer_in() {
        let mut rt = runtime((900.0, 600.0));
        rt.update(|s, _| {
            let named = |name: &str| Ok(vec![Sandbox { name: name.into(), ..Sandbox::default() }]);
            let (older, newer) = (s.listings.next(), s.listings.next());
            assert!(listed(s, (newer, named("new"))));
            assert!(!listed(s, (older, named("old"))), "dropped");
        });
        assert_eq!(rt.state.inventory.sandboxes()[0].name, "new");
    }

    #[test]
    fn a_list_that_keeps_failing_looks_for_sbx_again() {
        // sbx moved after launch: the path Pail found no longer runs.
        static CHECKS: AtomicUsize = AtomicUsize::new(0);
        fn check() -> Cli {
            let path = if CHECKS.fetch_add(1, Ordering::SeqCst) == 0 { "/old/sbx" } else { "/new/sbx" };
            Cli::Ready { path: path.into(), version: "v0.55.0".into() }
        }
        fn list(sbx: &Path) -> Result<Vec<Sandbox>, String> {
            if sbx == Path::new("/old/sbx") { Err("Couldn't run /old/sbx: No such file or directory".into()) } else { Ok(samples()) }
        }
        let mut rt = launch_with((900.0, 600.0), Backend { check, list, ..offline() });
        wait_until(&mut rt, |s| matches!(s.inventory, Inventory::Failed(_)));
        click(&mut rt, "inventory-reload");
        wait_until(&mut rt, loaded);
        assert_eq!(rt.state.cli, Cli::Ready { path: "/new/sbx".into(), version: "v0.55.0".into() });
        assert_eq!(rt.state.inventory.sandboxes().len(), samples().len());
    }

    #[test]
    fn without_sbx_settings_says_the_account_needs_it() {
        let mut rt = launch((900.0, 600.0), || Cli::Missing);
        wait_for(&mut rt, |cli| *cli == Cli::Missing);
        rt.update(open_settings);
        settle(&mut rt);
        click(&mut rt, "settings-nav-accounts");
        assert_eq!(text_of(&rt, "account-status").as_deref(), Some("Needs sbx, which Pail can't find or run."));
        assert!(rt.find("account-sign-in").is_none());
    }

    #[test]
    fn coming_back_after_installing_the_cli_finds_it() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn installed_meanwhile() -> Cli {
            if CALLS.fetch_add(1, Ordering::SeqCst) == 0 { Cli::Missing } else { sample_ready() }
        }

        let mut rt = launch((900.0, 600.0), installed_meanwhile);
        wait_for(&mut rt, |cli| *cli == Cli::Missing);
        focus_window(&mut rt);
        wait_until(&mut rt, loaded);
        assert_shows(&rt, &samples()[0]);
    }

    /// Clicks New Sandbox: the form opens on its own, with no folder picker yet.
    fn open_new_sandbox(rt: &mut Runtime<State>) {
        click(rt, "new-sandbox-button");
        assert!(rt.state.draft.is_open(), "the form opens straight away");
        assert!(rt.file_dialog().is_none(), "no folder picker until Choose…");
    }

    /// Clicks Choose… and answers the folder picker with `folder`, or cancels it.
    fn choose_in(rt: &mut Runtime<State>, folder: Option<&str>) {
        click(rt, "new-choose");
        let (kind, _) = rt.file_dialog().expect("the folder picker is open");
        assert_eq!(kind, rune::FileDialogKind::Folder);
        rt.resolve_file_dialog(folder.map(PathBuf::from)).unwrap();
        settle(rt);
    }

    #[test]
    fn new_sandbox_opens_an_empty_form_with_the_name_focused() {
        let mut rt = runtime((900.0, 600.0));
        open_new_sandbox(&mut rt);
        assert!(rt.elements().iter().any(|e| e.path.contains("new-sandbox-dialog")), "the form opens as a dialog");
        assert_eq!(text_of(&rt, "new-folder/value").as_deref(), Some("No folder chosen"));
        assert_eq!(text_of(&rt, "new-agent/value").as_deref(), Some("Codex"));
        assert!(rt.find("new-command").is_none(), "no command until there's a name and a folder");
        assert!(!rt.elements().iter().any(|e| e.text.as_deref() == Some("Enter a name.")), "an empty name isn't an error yet");

        rt.paste("my-box");
        settle(&mut rt);
        assert_eq!(rt.state.draft.name.text, "my-box", "typing goes straight to the name");
        assert_shows(&rt, &samples()[0]);
    }

    #[test]
    fn cancelling_the_folder_picker_leaves_the_form_as_it_was() {
        let mut rt = runtime((900.0, 600.0));
        open_new_sandbox(&mut rt);
        rt.paste("my-box");
        settle(&mut rt);
        choose_in(&mut rt, None);
        assert!(rt.state.draft.is_open());
        assert_eq!(rt.state.draft.name.text, "my-box");
        assert_eq!(text_of(&rt, "new-folder/value").as_deref(), Some("No folder chosen"));
        assert!(rt.file_dialog().is_none());
    }

    #[test]
    fn a_folder_with_spaces_fills_in_the_form() {
        let mut rt = runtime((900.0, 600.0));
        open_new_sandbox(&mut rt);
        choose_in(&mut rt, Some("/Users/dev/code/My Website"));
        assert_eq!(text_of(&rt, "new-folder/value").as_deref(), Some("/Users/dev/code/My Website"), "the full path");
        assert_eq!(rt.state.draft.name.text, "codex-my-website", "an empty name takes the suggestion");
        assert_eq!(text_of(&rt, "new-command/value").as_deref(), Some("sbx create --name codex-my-website codex '/Users/dev/code/My Website'"));
        assert_shows(&rt, &samples()[0]);
    }

    #[test]
    fn a_name_typed_first_is_kept_when_a_folder_is_chosen() {
        let mut rt = runtime((900.0, 600.0));
        open_new_sandbox(&mut rt);
        rt.paste("my-box");
        settle(&mut rt);
        choose_in(&mut rt, Some("/Users/dev/code/site"));
        assert_eq!(rt.state.draft.name.text, "my-box");
        assert_eq!(text_of(&rt, "new-command/value").as_deref(), Some("sbx create --name my-box codex /Users/dev/code/site"));
    }

    #[test]
    fn the_name_is_checked() {
        let mut rt = runtime((900.0, 600.0));
        open_new_sandbox(&mut rt);
        choose_in(&mut rt, Some("/Users/dev/code/site"));
        rt.update(|s, _| s.draft.name = rune::TextEdit::new("codex-pail"));
        settle(&mut rt);
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("A sandbox named codex-pail already exists.")));
        assert_eq!(text_of(&rt, "new-command/value").as_deref(), Some("sbx create --name codex-pail codex /Users/dev/code/site"));
    }

    #[test]
    fn choose_picks_another_folder_starting_beside_the_first() {
        let mut rt = runtime((900.0, 600.0));
        open_new_sandbox(&mut rt);
        choose_in(&mut rt, Some("/Users/dev/code/one"));
        click(&mut rt, "new-choose");
        let (_, options) = rt.file_dialog().expect("the folder picker is open again");
        assert_eq!(options.directory.as_deref(), Some(Path::new("/Users/dev/code")));
        rt.resolve_file_dialog(Some("/Users/dev/code/two".into())).unwrap();
        settle(&mut rt);
        assert_eq!(text_of(&rt, "new-folder/value").as_deref(), Some("/Users/dev/code/two"));
        assert_eq!(rt.state.draft.name.text, "codex-two", "an untouched suggestion follows the folder");
    }

    #[test]
    fn cancel_esc_or_a_click_outside_closes_the_form_and_runs_nothing() {
        let mut rt = runtime((900.0, 600.0));
        open_new_sandbox(&mut rt);
        click(&mut rt, "new-cancel");
        assert!(!rt.state.draft.is_open());
        assert_shows(&rt, &samples()[0]);

        open_new_sandbox(&mut rt);
        choose_in(&mut rt, Some("/Users/dev/code/site"));
        click(&mut rt, "new-name");
        press(&mut rt, Key::Escape);
        assert!(!rt.state.draft.is_open(), "Esc closes it, even from the name field");
        assert_shows(&rt, &samples()[0]);

        open_new_sandbox(&mut rt);
        assert_eq!(rt.state.draft.name.text, "", "a reopened form starts empty");
        click(&mut rt, &samples()[2].name);
        assert!(!rt.state.draft.is_open(), "a click outside the dialog closes it");
        assert_shows(&rt, &samples()[0]);
        assert_eq!(rt.state.inventory.sandboxes().len(), samples().len(), "nothing was created");
    }

    /// A sandbox `sbx create` made on `folder`, as `sbx ls` would then list it.
    fn made(name: &str, folder: &Path) -> Sandbox {
        Sandbox { name: name.into(), status: "running".into(), agent: AGENT.into(), workspaces: vec![folder.display().to_string()] }
    }

    #[test]
    fn create_runs_sbx_and_selects_the_new_sandbox() {
        static MADE: Mutex<Vec<(String, String, PathBuf)>> = Mutex::new(Vec::new());
        fn create(_: &Path, name: &str, agent: &str, folder: &Path) -> Result<(), String> {
            MADE.lock().unwrap().push((name.into(), agent.into(), folder.into()));
            Ok(())
        }
        fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
            Ok(samples().into_iter().chain(MADE.lock().unwrap().iter().map(|(name, _, folder)| made(name, folder))).collect())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list, create, ..offline() });
        wait_until(&mut rt, loaded);
        open_new_sandbox(&mut rt);
        choose_in(&mut rt, Some("/Users/dev/code/My Website"));
        click(&mut rt, "new-create");
        wait_until(&mut rt, |s| !s.draft.is_open());

        let folder = Path::new("/Users/dev/code/My Website");
        assert_eq!(*MADE.lock().unwrap(), [("codex-my-website".to_owned(), "codex".to_owned(), folder.to_path_buf())]);
        assert!(rt.find("codex-my-website").is_some(), "the new sandbox is listed");
        assert_shows(&rt, &made("codex-my-website", folder));
    }

    #[test]
    fn a_double_click_or_return_while_creating_creates_once() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        static GO: Mutex<()> = Mutex::new(());
        fn create(_: &Path, _: &str, _: &str, _: &Path) -> Result<(), String> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            drop(GO.lock());
            Ok(())
        }
        fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
            let created = (CALLS.load(Ordering::SeqCst) > 0).then(|| made("my-box", Path::new("/Users/dev/code/site")));
            Ok(samples().into_iter().chain(created).collect())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list, create, ..offline() });
        wait_until(&mut rt, loaded);
        open_new_sandbox(&mut rt);
        rt.paste("my-box");
        choose_in(&mut rt, Some("/Users/dev/code/site"));

        let go = GO.lock().unwrap();
        click(&mut rt, "new-create");
        click(&mut rt, "new-create");
        rt.update(create_from_menu_or_return);
        settle(&mut rt);
        assert!(rt.state.draft.creating);
        rt.update(new_sandbox);
        settle(&mut rt);
        assert!(rt.state.draft.creating && rt.state.draft.name.text == "my-box", "⌘N doesn't replace the form while it creates");

        press(&mut rt, Key::Escape);
        click(&mut rt, "new-cancel");
        click(&mut rt, &samples()[2].name);
        assert!(rt.state.draft.is_open(), "it can't be closed while sbx create runs");

        drop(go);
        wait_until(&mut rt, |s| !s.draft.is_open());
        assert_eq!(CALLS.load(Ordering::SeqCst), 1, "created once");
        assert_eq!(rt.state.selected.as_deref(), Some("my-box"));
    }

    /// Return in the name field runs the same action as the Create button.
    fn create_from_menu_or_return(s: &mut State, tx: &mut Tx) { create(s, tx) }

    #[test]
    fn a_name_collision_keeps_the_form_for_another_try() {
        static TRIED: Mutex<Vec<String>> = Mutex::new(Vec::new());
        fn create(_: &Path, name: &str, _: &str, _: &Path) -> Result<(), String> {
            TRIED.lock().unwrap().push(name.into());
            if name == "codex-site" {
                return Err("error: sandbox 'codex-site' already exists; connect to the existing sandbox\n  try: sbx run --name codex-site".into());
            }
            Ok(())
        }
        fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
            // codex-site was made in Terminal after Pail's first listing, so trying it fails; any
            // other name tried was made by Pail.
            let made_since = TRIED.lock().unwrap().iter().map(|n| made(n, Path::new("/Users/dev/code/site"))).collect::<Vec<_>>();
            Ok(samples().into_iter().chain(made_since).collect())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list, create, ..offline() });
        wait_until(&mut rt, loaded);
        open_new_sandbox(&mut rt);
        choose_in(&mut rt, Some("/Users/dev/code/site"));
        click(&mut rt, "new-create");
        wait_until(&mut rt, |s| !s.draft.creating && s.inventory.sandboxes().iter().any(|r| r.name == "codex-site"));

        assert!(rt.state.draft.is_open(), "the form stays up");
        assert_eq!(rt.state.draft.name.text, "codex-site");
        assert_eq!(rt.state.draft.folder.as_deref(), Some(Path::new("/Users/dev/code/site")));
        let shown = |rt: &Runtime<State>, t: &str| rt.elements().iter().any(|e| e.text.as_deref().is_some_and(|x| x.contains(t)));
        assert!(shown(&rt, "Couldn't create the sandbox") && shown(&rt, "already exists; connect to the existing sandbox"), "sbx's error is shown");
        assert!(shown(&rt, "A sandbox named codex-site already exists."), "the refreshed list marks the name taken");
        assert_eq!(rt.state.selected.as_deref(), Some(LONG_NAME), "the selection is untouched");

        click(&mut rt, "new-create");
        assert_eq!(TRIED.lock().unwrap().len(), 1, "Create waits for a name that's free");
        rt.update(|s, _| s.draft.name = rune::TextEdit::new("my-site"));
        settle(&mut rt);
        click(&mut rt, "new-create");
        wait_until(&mut rt, |s| !s.draft.is_open());
        assert_eq!(*TRIED.lock().unwrap(), ["codex-site", "my-site"]);
        assert_eq!(rt.state.selected.as_deref(), Some("my-site"));
    }

    #[test]
    fn create_waits_for_a_name_and_a_folder() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn create(_: &Path, _: &str, _: &str, _: &Path) -> Result<(), String> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list: list_samples, create, ..offline() });
        wait_until(&mut rt, loaded);
        open_new_sandbox(&mut rt);
        click(&mut rt, "new-create");
        rt.paste("my-box");
        settle(&mut rt);
        click(&mut rt, "new-create");
        press(&mut rt, Key::Enter);
        rt.update(|s, _| s.draft.name = rune::TextEdit::new("bad name"));
        rt.update(|s, _| s.draft.choose("/Users/dev/code/site".into()));
        settle(&mut rt);
        click(&mut rt, "new-create");
        assert_eq!(CALLS.load(Ordering::SeqCst), 0);
        assert!(rt.state.draft.is_open() && !rt.state.draft.creating);
    }

    /// A fresh folder for Open in Terminal's scripts, named for `test`, with a space in it.
    fn scripts_dir(rt: &mut Runtime<State>, test: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pail test {}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        rt.update(|s, _| s.scripts = dir.clone());
        dir
    }

    /// Runs frames until Open in Terminal's background write has asked macOS to open something,
    /// or failed, and returns what it asked to open.
    fn opened_paths(rt: &mut Runtime<State>) -> Vec<PathBuf> {
        let start = std::time::Instant::now();
        let mut paths = Vec::new();
        while paths.is_empty() && rt.state.open_failed.is_none() && start.elapsed() < Duration::from_secs(2) {
            std::thread::sleep(Duration::from_millis(2));
            rt.frame(1.0 / 60.0);
            paths.extend(rt.take_path_requests().into_iter().map(|r| { assert_eq!(r.action, rune::PathAction::Open); r.path }));
        }
        settle(rt);
        paths.extend(rt.take_path_requests().into_iter().map(|r| r.path));
        paths
    }

    #[test]
    fn open_in_terminal_runs_sbx_for_the_selected_sandbox() {
        let mut rt = runtime((900.0, 600.0));
        let dir = scripts_dir(&mut rt, "open");
        let sbx = Path::new("/opt/homebrew/bin/sbx");

        click(&mut rt, "detail-open");
        let script = dir.join(format!("{LONG_NAME}.command"));
        assert_eq!(opened_paths(&mut rt), std::slice::from_ref(&script), "a running sandbox");
        assert_eq!(std::fs::read_to_string(&script).unwrap(), session::script(sbx, &samples()[0]));

        // A stopped one, which sbx run starts.
        let later = clock(&mut rt) + OPEN_COOLDOWN;
        step_to(&mut rt, later);
        click(&mut rt, "codex-pail");
        click(&mut rt, "detail-open");
        let script = dir.join("codex-pail.command");
        assert_eq!(opened_paths(&mut rt), std::slice::from_ref(&script), "a stopped sandbox");
        assert!(std::fs::read_to_string(&script).unwrap().ends_with("cd -- /Users/dev/code/pail 2>/dev/null || cd\nexec /opt/homebrew/bin/sbx run --name codex-pail\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn opening_lists_again_soon_though_pail_is_behind_terminal() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn counted(_: &Path) -> Result<Vec<Sandbox>, String> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Ok(samples())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { check: sample_ready, list: counted, create: create_ok, ..offline() });
        wait_until(&mut rt, loaded);
        let dir = scripts_dir(&mut rt, "open-refresh");
        // Behind other windows, after the refresh already due, the next is 30 s off.
        rt.window_focus(false);
        let due = rt.state.next_poll;
        step_to(&mut rt, due + 0.1);
        wait_until(&mut rt, |s| !s.listing);

        rt.update(open_session);
        assert_eq!(opened_paths(&mut rt).len(), 1);
        let (before, opened_at) = (CALLS.load(Ordering::SeqCst), clock(&mut rt));
        assert!(rt.state.next_poll - opened_at < POLL_BEHIND / 2.0, "the next refresh moved up");
        step_to(&mut rt, opened_at + OPEN_REFRESH + 0.1);
        wait_until(&mut rt, |s| !s.listing);
        assert_eq!(CALLS.load(Ordering::SeqCst), before + 1, "listed again within {OPEN_REFRESH} s, not {POLL_BEHIND}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_double_click_opens_one_terminal_window() {
        let mut rt = runtime((900.0, 600.0));
        let dir = scripts_dir(&mut rt, "open-twice");
        // Two presses a frame apart, then ⌘O.
        let (x, y) = rt.find("detail-open").unwrap();
        for _ in 0..2 {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        }
        rt.update(open_session);
        settle(&mut rt);
        assert!(rt.state.opening_until.is_some());
        assert_eq!(text_of(&rt, "detail-open/label").as_deref(), Some("Opening…"));
        assert_eq!(opened_paths(&mut rt).len(), 1);

        let later = clock(&mut rt) + OPEN_COOLDOWN + 0.1;
        step_to(&mut rt, later);
        settle(&mut rt);
        assert_eq!(text_of(&rt, "detail-open/label").as_deref(), Some("Open in Terminal"), "ready again after a moment");
        click(&mut rt, "detail-open");
        assert_eq!(opened_paths(&mut rt).len(), 1, "a later press opens another window");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_script_that_cant_be_written_says_so_on_its_sandbox() {
        let mut rt = runtime((900.0, 600.0));
        let dir = scripts_dir(&mut rt, "open-blocked");
        // A file where the folder should be.
        std::fs::write(&dir, "").unwrap();
        click(&mut rt, "detail-open");
        assert!(opened_paths(&mut rt).is_empty());
        let shown = text_of(&rt, "detail-open-error").unwrap_or_default();
        assert!(shown.starts_with("Couldn't write the script for Terminal:"), "{shown}");

        click(&mut rt, "codex-pail");
        assert!(rt.find("detail-open-error").is_none(), "only on the sandbox it failed for");
        click(&mut rt, LONG_NAME);
        assert!(rt.find("detail-open-error").is_some());
        let _ = std::fs::remove_file(&dir);
    }

    #[test]
    fn open_in_terminal_needs_a_selected_sandbox() {
        let mut rt = runtime((900.0, 600.0));
        let dir = scripts_dir(&mut rt, "open-none");
        rt.update(|s, _| s.selected = None);
        rt.update(open_session);
        assert!(opened_paths(&mut rt).is_empty());
        assert!(!dir.exists(), "nothing written");
    }

    /// The samples, with `stopped` listed as stopped.
    fn samples_with_stopped(stopped: &[String]) -> Vec<Sandbox> {
        samples().into_iter()
            .map(|sb| if stopped.contains(&sb.name) { Sandbox { status: "stopped".into(), ..sb } } else { sb })
            .collect()
    }

    #[test]
    fn stop_runs_sbx_then_shows_the_sandbox_stopped_and_open_starts_it_again() {
        static STOPPED: Mutex<Vec<String>> = Mutex::new(Vec::new());
        fn stop(_: &Path, name: &str) -> Result<(), String> {
            STOPPED.lock().unwrap().push(name.into());
            Ok(())
        }
        fn list(_: &Path) -> Result<Vec<Sandbox>, String> { Ok(samples_with_stopped(&STOPPED.lock().unwrap())) }
        let mut rt = launch_with((900.0, 600.0), Backend { list, stop, ..offline() });
        wait_until(&mut rt, loaded);
        let dir = scripts_dir(&mut rt, "stop");
        assert_eq!(text_of(&rt, "detail-stop/label").as_deref(), Some("Stop"));

        click(&mut rt, "detail-stop");
        wait_until(&mut rt, |s| s.stopping.is_empty());
        assert_eq!(*STOPPED.lock().unwrap(), [LONG_NAME]);
        assert_eq!(status_of(&rt.state, LONG_NAME).as_deref(), Some("stopped"), "listed again after stopping");
        assert!(rt.find("detail-stop").is_none(), "nothing left to stop");
        assert_eq!(text_of(&rt, "detail-open/label").as_deref(), Some("Open in Terminal"));

        // Open starts it again: sbx run does that.
        click(&mut rt, "detail-open");
        let script = dir.join(format!("{LONG_NAME}.command"));
        assert_eq!(opened_paths(&mut rt), std::slice::from_ref(&script));
        assert!(std::fs::read_to_string(&script).unwrap().ends_with(&format!("exec /opt/homebrew/bin/sbx run --name {LONG_NAME}\n")));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn while_stopping_stop_and_open_wait() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        static RELEASE: Mutex<bool> = Mutex::new(false);
        fn stop(_: &Path, _: &str) -> Result<(), String> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            while !*RELEASE.lock().unwrap() { std::thread::sleep(Duration::from_millis(2)) }
            Ok(())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { stop, ..offline() });
        wait_until(&mut rt, loaded);
        let dir = scripts_dir(&mut rt, "stop-twice");

        // Two presses a frame apart, then the menu.
        let (x, y) = rt.find("detail-stop").unwrap();
        for _ in 0..2 {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        }
        rt.update(stop_sandbox);
        settle(&mut rt);
        assert_eq!(CALLS.load(Ordering::SeqCst), 1, "stopped once");
        assert_eq!(text_of(&rt, "detail-stop/label").as_deref(), Some("Stopping…"));
        assert_eq!(text_of(&rt, "detail-sandbox/sandbox-status").as_deref(), Some("Stopping"));
        assert_eq!(text_of(&rt, &format!("{LONG_NAME}/sandbox-status")).as_deref(), Some("Stopping"), "the sidebar says so too");

        // Open is greyed out, and ⌘O waits too.
        click(&mut rt, "detail-open");
        rt.update(open_session);
        assert!(opened_paths(&mut rt).is_empty(), "not opened while stopping");

        *RELEASE.lock().unwrap() = true;
        wait_until(&mut rt, |s| s.stopping.is_empty());
        click(&mut rt, "detail-open");
        assert_eq!(opened_paths(&mut rt).len(), 1, "opens once stopped");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stopping_closes_the_rex_session_pail_opened_and_open_waits_for_it() {
        static CLOSED: Mutex<Vec<(PathBuf, String)>> = Mutex::new(Vec::new());
        static REFUSE: Mutex<bool> = Mutex::new(false);
        static HOLD_CLOSE: Mutex<()> = Mutex::new(());
        fn close(rex: &Path, session: &str) -> Result<(), String> {
            let _wait = HOLD_CLOSE.lock().unwrap();
            CLOSED.lock().unwrap().push((rex.to_owned(), session.into()));
            Ok(())
        }
        fn stop(_: &Path, _: &str) -> Result<(), String> {
            if *REFUSE.lock().unwrap() { Err("error: sandboxd is not running".into()) } else { Ok(()) }
        }
        fn rex() -> Option<Rex> { Some(Rex { app: "/Applications/Rex.app".into(), cli: "/Applications/Rex.app/rex".into() }) }
        fn list(_: &Path) -> Result<Vec<Sandbox>, String> { Ok(samples_with_running(&["opencode-website"])) }
        let mut rt = launch_with((900.0, 600.0), Backend { list, stop, find_rex: rex, close_rex_session: close, ..offline() });
        wait_until(&mut rt, loaded);
        let dir = scripts_dir(&mut rt, "stop-rex");
        rt.update(|s, _| s.open_in = OpenIn::Terminal);

        // Never opened in Rex by Pail: a session with its name isn't Pail's to close.
        click(&mut rt, "detail-stop");
        wait_until(&mut rt, |s| s.stopping.is_empty());
        assert!(CLOSED.lock().unwrap().is_empty());

        // Opened in Rex: Pail keeps the session's ID.
        rt.update(|s, _| { s.rex_sessions.insert("opencode-website".into(), "session:mine".into()); });
        click(&mut rt, "opencode-website");
        *REFUSE.lock().unwrap() = true;
        click(&mut rt, "detail-stop");
        wait_until(&mut rt, |s| s.stopping.is_empty() && s.stop_failed.is_some());
        assert!(CLOSED.lock().unwrap().is_empty(), "a failed stop leaves it running, and its session");

        *REFUSE.lock().unwrap() = false;
        let hold = HOLD_CLOSE.lock().unwrap();
        click(&mut rt, "detail-stop");
        settle(&mut rt);
        assert_eq!(text_of(&rt, "detail-stop/label").as_deref(), Some("Stopping…"), "still stopping while the session closes");
        rt.update(open_session);
        assert!(opened_paths(&mut rt).is_empty(), "Open can't add a tab to a session that's closing");
        drop(hold);
        wait_until(&mut rt, |s| s.stopping.is_empty());
        assert_eq!(*CLOSED.lock().unwrap(), [(PathBuf::from("/Applications/Rex.app/rex"), "session:mine".to_owned())]);
        assert!(!rt.state.rex_sessions.contains_key("opencode-website"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The samples, with `running` listed as running.
    fn samples_with_running(running: &[&str]) -> Vec<Sandbox> {
        samples().into_iter()
            .map(|sb| if running.contains(&sb.name.as_str()) { Sandbox { status: "running".into(), ..sb } } else { sb })
            .collect()
    }

    #[test]
    fn opening_in_rex_keeps_the_session_for_stop() {
        let dir = std::env::temp_dir().join(format!("pail test {}-rex-keeps", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let cli = dir.join("rex");
        std::fs::write(&cli, "#!/bin/sh\ncase \"$1\" in\n  ls) echo '{\"sessions\":[]}' ;;\n  new) echo '{\"session_id\":\"session:fresh\"}' ;;\n  client) echo '{\"clients\":[]}' ;;\nesac\n").unwrap();
        std::fs::set_permissions(&cli, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let mut rt = runtime((900.0, 600.0));
        let rex = Rex { app: dir.join("Rex.app"), cli };
        rt.update(move |s, _| { s.rex = Some(rex.clone()); s.open_in = OpenIn::Rex; });
        click(&mut rt, "detail-open");
        assert_eq!(opened_paths(&mut rt), [dir.join("Rex.app")]);
        assert_eq!(rt.state.rex_sessions.get(LONG_NAME).map(String::as_str), Some("session:fresh"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_stop_says_why_on_its_sandbox_and_lists_again() {
        static LISTS: AtomicUsize = AtomicUsize::new(0);
        fn counted(_: &Path) -> Result<Vec<Sandbox>, String> {
            LISTS.fetch_add(1, Ordering::SeqCst);
            Ok(samples())
        }
        fn refuse(_: &Path, _: &str) -> Result<(), String> { Err("error: sandboxd is not running".into()) }
        let mut rt = launch_with((900.0, 600.0), Backend { list: counted, stop: refuse, ..offline() });
        wait_until(&mut rt, loaded);
        wait_until(&mut rt, |s| !s.listing);
        let before = LISTS.load(Ordering::SeqCst);

        click(&mut rt, "detail-stop");
        wait_until(&mut rt, |s| s.stopping.is_empty());
        assert_eq!(text_of(&rt, "detail-stop-error").as_deref(), Some("error: sandboxd is not running"));
        assert!(LISTS.load(Ordering::SeqCst) > before, "listed again to show what's so");
        assert_eq!(text_of(&rt, "detail-stop/label").as_deref(), Some("Stop"), "still running, so Stop is back");

        click(&mut rt, "opencode-website");
        assert!(rt.find("detail-stop-error").is_none(), "only on the sandbox it failed for");
        click(&mut rt, LONG_NAME);
        assert!(rt.find("detail-stop-error").is_some());
    }

    #[test]
    fn only_a_running_sandbox_can_be_stopped() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn stop(_: &Path, _: &str) -> Result<(), String> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { stop, ..offline() });
        wait_until(&mut rt, loaded);
        for name in ["codex-pail", "opencode-website", "copilot-data-pipeline"] {
            click(&mut rt, name);
            assert!(rt.find("detail-stop").is_none(), "{name} has no Stop");
            rt.update(stop_sandbox);
            settle(&mut rt);
        }
        rt.update(|s, _| s.selected = None);
        rt.update(stop_sandbox);
        settle(&mut rt);
        assert_eq!(CALLS.load(Ordering::SeqCst), 0, "the menu does nothing either");
    }

    /// Opens Remove's confirmation for `name`, which the samples list as stopped.
    fn ask_to_remove(rt: &mut Runtime<State>, name: &str) {
        click(rt, name);
        click(rt, "detail-remove");
        assert_eq!(rt.state.removal.as_ref().map(|r| r.name.as_str()), Some(name));
        assert_eq!(text_of(rt, "remove-title").as_deref(), Some(name));
    }

    #[test]
    fn remove_asks_for_the_name_then_removes_only_that_sandbox() {
        static REMOVED: Mutex<Vec<String>> = Mutex::new(Vec::new());
        fn remove(_: &Path, name: &str) -> Result<(), String> {
            REMOVED.lock().unwrap().push(name.into());
            Ok(())
        }
        fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
            Ok(samples().into_iter().filter(|sb| !REMOVED.lock().unwrap().contains(&sb.name)).collect())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { list, remove, ..offline() });
        wait_until(&mut rt, loaded);
        ask_to_remove(&mut rt, "codex-pail");
        assert_eq!(text_of(&rt, "remove-kept").as_deref(), Some("The files in /Users/dev/code/pail stay on your Mac."));

        // Not until the name is typed exactly.
        click(&mut rt, "remove-confirm");
        rt.paste("codex-pai");
        settle(&mut rt);
        click(&mut rt, "remove-confirm");
        rt.update(remove_sandbox);
        settle(&mut rt);
        assert!(REMOVED.lock().unwrap().is_empty(), "nothing removed before the name matches");

        rt.paste("l");
        settle(&mut rt);
        click(&mut rt, "remove-confirm");
        wait_until(&mut rt, |s| s.removal.is_none() && !s.listing);
        assert_eq!(*REMOVED.lock().unwrap(), ["codex-pail"]);
        assert!(rt.find("codex-pail").is_none(), "gone from the list");
        assert_eq!(rt.state.inventory.sandboxes().len(), samples().len() - 1, "only that one");
        assert_eq!(rt.state.selected, None);
    }

    #[test]
    fn cancel_or_esc_keeps_the_sandbox() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn remove(_: &Path, _: &str) -> Result<(), String> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { remove, ..offline() });
        wait_until(&mut rt, loaded);
        ask_to_remove(&mut rt, "codex-pail");
        rt.paste("codex-pail");
        settle(&mut rt);
        click(&mut rt, "remove-cancel");
        assert!(rt.state.removal.is_none());

        ask_to_remove(&mut rt, "codex-pail");
        assert_eq!(rt.state.removal.as_ref().unwrap().typed.text, "", "a new confirmation starts empty");
        rt.paste("codex-pail");
        press(&mut rt, Key::Escape);
        assert!(rt.state.removal.is_none(), "Esc closes it, even from the name field");
        assert_eq!(CALLS.load(Ordering::SeqCst), 0);
        assert!(rt.find("codex-pail").is_some());
        assert_eq!(rt.state.selected.as_deref(), Some("codex-pail"));
    }

    #[test]
    fn while_removing_it_removes_once_and_waits() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        static HOLD: Mutex<()> = Mutex::new(());
        fn remove(_: &Path, _: &str) -> Result<(), String> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            drop(HOLD.lock());
            Ok(())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { remove, ..offline() });
        wait_until(&mut rt, loaded);
        let dir = scripts_dir(&mut rt, "remove-open");
        ask_to_remove(&mut rt, "codex-pail");
        rt.paste("codex-pail");
        settle(&mut rt);

        let hold = HOLD.lock().unwrap();
        let (x, y) = rt.find("remove-confirm").unwrap();
        for _ in 0..2 {
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        }
        rt.update(remove_sandbox);
        settle(&mut rt);
        assert_eq!(text_of(&rt, "remove-confirm/label").as_deref(), Some("Removing…"));
        press(&mut rt, Key::Escape);
        click(&mut rt, "remove-cancel");
        assert!(rt.state.removal.is_some(), "it can't be closed while sbx rm runs");
        rt.update(open_session);
        rt.update(new_sandbox);
        rt.update(open_settings);
        settle(&mut rt);
        assert!(opened_paths(&mut rt).is_empty(), "⌘O doesn't start the sandbox being removed");
        assert!(!rt.state.draft.is_open() && !rt.state.settings_open, "no other dialog over it");

        drop(hold);
        wait_until(&mut rt, |s| s.removal.is_none());
        assert_eq!(CALLS.load(Ordering::SeqCst), 1, "removed once");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_failed_removal_says_why_and_keeps_the_dialog() {
        static LISTS: AtomicUsize = AtomicUsize::new(0);
        fn counted(_: &Path) -> Result<Vec<Sandbox>, String> {
            LISTS.fetch_add(1, Ordering::SeqCst);
            Ok(samples())
        }
        fn refuse(_: &Path, _: &str) -> Result<(), String> { Err("error: sandboxd is not running".into()) }
        let mut rt = launch_with((900.0, 600.0), Backend { list: counted, remove: refuse, ..offline() });
        wait_until(&mut rt, loaded);
        wait_until(&mut rt, |s| !s.listing);
        ask_to_remove(&mut rt, "codex-pail");
        rt.paste("codex-pail");
        settle(&mut rt);
        // No timed refresh during this, so any listing is the one after the failure.
        rt.update(|s, tx| s.next_poll = tx.clock() + 1e6);
        let before = LISTS.load(Ordering::SeqCst);
        click(&mut rt, "remove-confirm");
        wait_until(&mut rt, |s| s.removal.as_ref().is_some_and(|r| r.error.is_some()));
        assert!(rt.elements().iter().any(|e| e.text.as_deref() == Some("error: sandboxd is not running")), "sbx's error is shown");
        assert_eq!(text_of(&rt, "remove-confirm/label").as_deref(), Some("Remove"), "ready to try again");
        wait_until(&mut rt, |_| LISTS.load(Ordering::SeqCst) > before);
        assert!(rt.find("codex-pail").is_some());
    }

    #[test]
    fn only_a_stopped_sandbox_can_be_removed() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn remove(_: &Path, _: &str) -> Result<(), String> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { remove, ..offline() });
        wait_until(&mut rt, loaded);
        for name in [LONG_NAME, "opencode-website", "copilot-data-pipeline"] {
            click(&mut rt, name);
            assert!(rt.find("detail-remove").is_none(), "{name} has no Remove");
            rt.update(ask_remove);
            assert!(rt.state.removal.is_none(), "the menu does nothing for {name}");
        }
        // Not over the New Sandbox form either.
        click(&mut rt, "codex-pail");
        rt.update(new_sandbox);
        rt.update(ask_remove);
        assert!(rt.state.removal.is_none());
        assert_eq!(CALLS.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn settings_lists_the_shortcuts_the_menus_use() {
        let mut rt = runtime((900.0, 600.0));
        click(&mut rt, "settings-button");
        click(&mut rt, "settings-nav-shortcuts");
        assert_eq!(text_of(&rt, "settings-crumb").as_deref(), Some("Shortcuts"));
        let caps = |rt: &Runtime<State>, row: &str| -> Vec<String> {
            (0..3).filter_map(|i| text_of(rt, &format!("{row}/keys/key{i}"))).collect()
        };
        let menu = |shortcut: &str| shortcuts::parse(shortcut).menu_keycaps();
        assert_eq!(caps(&rt, "shortcuts-sandboxes-0"), menu(shortcuts::NEW_SANDBOX));
        assert_eq!(caps(&rt, "shortcuts-sandboxes-1"), menu(shortcuts::OPEN_SESSION));
        assert_eq!(caps(&rt, "shortcuts-sandboxes-2"), menu(shortcuts::REFRESH));
        assert_eq!(caps(&rt, "shortcuts-app-0"), menu(shortcuts::SETTINGS));
        assert_eq!(caps(&rt, "shortcuts-sandboxes-0"), ["⌘", "N"]);
        assert_eq!(text_of(&rt, "shortcuts-sandboxes-3/action").as_deref(), Some("Select the previous or next sandbox"));
        assert!(rt.find("shortcuts-menu-note").is_some());
    }

    /// Picks `label` in Settings' Open sessions in control.
    fn choose_open_in(rt: &mut Runtime<State>, label: &str) {
        let [x, y, w, h] = rt.elements().into_iter()
            .find(|e| e.path.contains("/settings-open-in/") && e.role == "radio" && e.label.as_deref() == Some(label))
            .unwrap_or_else(|| panic!("no {label} choice")).rect;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        settle(rt);
    }

    #[test]
    fn settings_picks_the_app_open_uses_and_keeps_it() {
        let mut rt = runtime((900.0, 600.0));
        assert_eq!(text_of(&rt, "detail-open/label").as_deref(), Some("Open in Terminal"), "Terminal without Rex");
        click(&mut rt, "settings-button");
        assert!(rt.state.settings_open);
        assert_eq!(text_of(&rt, "settings-crumb").as_deref(), Some("General"));
        assert!(rt.find("settings-open-in").is_none() && rt.find("settings-open-in-only").is_some(), "a menu only when Rex is installed");
        click(&mut rt, "settings-close");
        assert!(!rt.state.settings_open);

        rt.update(|s, _| s.rex = Some(Rex { app: "/Applications/Rex.app".into(), cli: "/Applications/Rex.app/rex".into() }));
        rt.update(open_settings);
        settle(&mut rt);
        choose_open_in(&mut rt, "Rex");
        assert_eq!(rt.state.open_in, OpenIn::Rex);
        assert_eq!(rt.state.prefs.get::<OpenIn>("open_sessions_in"), Some(OpenIn::Rex), "saved");
        assert!(rt.find("settings-rex-note").is_some(), "says how Rex can switch to the session");
        press(&mut rt, Key::Escape);
        assert!(!rt.state.settings_open, "Esc closes it");
        assert_eq!(text_of(&rt, "detail-open/label").as_deref(), Some("Open in Rex"));

        // Rex uninstalled since: Open falls back to Terminal and keeps the choice for its return.
        rt.update(|s, _| s.rex = None);
        settle(&mut rt);
        assert_eq!(text_of(&rt, "detail-open/label").as_deref(), Some("Open in Terminal"));
        assert_eq!(rt.state.open_in, OpenIn::Rex);
    }

    #[test]
    fn settings_and_new_sandbox_dont_open_over_each_other() {
        let mut rt = runtime((900.0, 600.0));
        open_new_sandbox(&mut rt);
        rt.update(open_settings);
        assert!(!rt.state.settings_open);
        click(&mut rt, "new-cancel");
        rt.update(open_settings);
        rt.update(new_sandbox);
        assert!(rt.state.settings_open && !rt.state.draft.is_open());
    }

    #[test]
    fn open_in_rex_opens_the_sandboxs_session_and_brings_rex_forward() {
        let mut rt = runtime((900.0, 600.0));
        let dir = scripts_dir(&mut rt, "rex");
        std::fs::create_dir_all(&dir).unwrap();
        // A stand-in rex that logs its arguments and knows no sessions yet.
        let log = dir.join("calls.log");
        let cli = dir.join("rex");
        std::fs::write(&cli, format!("#!/bin/sh\nfor a in \"$@\"; do printf '%s|' \"$a\"; done >> '{}'\necho >> '{}'\ncase \"$1\" in\n  ls) echo '{{\"sessions\":[]}}' ;;\n  new) echo '{{\"session_id\":\"session:new\"}}' ;;\n  client) echo '{{\"clients\":[]}}' ;;\nesac\n", log.display(), log.display())).unwrap();
        std::fs::set_permissions(&cli, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let app = dir.join("Rex.app");
        rt.update(|s, _| {
            s.rex = Some(Rex { app: app.clone(), cli: cli.clone() });
            s.open_in = OpenIn::Rex;
        });
        click(&mut rt, "codex-pail");
        click(&mut rt, "detail-open");
        assert_eq!(opened_paths(&mut rt), std::slice::from_ref(&app), "Rex comes to the front");
        let calls = std::fs::read_to_string(&log).unwrap();
        assert!(calls.contains("new|--cwd|"), "{calls}");
        assert!(calls.contains("|--window|codex-pail|--json|codex-pail|--|/opt/homebrew/bin/sbx|run|--name|codex-pail|"), "{calls}");
        assert!(!dir.join("codex-pail.command").exists(), "no Terminal script");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_rex_failure_says_so_on_its_sandbox() {
        let mut rt = runtime((900.0, 600.0));
        let dir = scripts_dir(&mut rt, "rex-fails");
        std::fs::create_dir_all(&dir).unwrap();
        let cli = dir.join("rex");
        std::fs::write(&cli, "#!/bin/sh\necho 'error: no Rex server is running' >&2\nexit 1\n").unwrap();
        std::fs::set_permissions(&cli, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        rt.update(|s, _| {
            s.rex = Some(Rex { app: dir.join("Rex.app"), cli: cli.clone() });
            s.open_in = OpenIn::Rex;
        });
        click(&mut rt, "detail-open");
        assert!(opened_paths(&mut rt).is_empty());
        assert_eq!(text_of(&rt, "detail-open-error").as_deref(), Some("Rex didn't open the session: error: no Rex server is running"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_sandbox_waits_for_the_cli() {
        let mut rt = launch((900.0, 600.0), || Cli::Missing);
        wait_for(&mut rt, |cli| *cli == Cli::Missing);
        assert!(rt.find("new-sandbox-button").is_none());
        rt.update(new_sandbox);
        settle(&mut rt);
        assert!(!rt.state.draft.is_open(), "⌘N does nothing without the CLI");
    }

    /// Opens Settings once sbx has said how the account is stored.
    fn open_settings_checked(rt: &mut Runtime<State>) {
        wait_until(rt, |s| s.openai != Account::Checking);
        click(rt, "settings-button");
        click(rt, "settings-nav-accounts");
        assert_eq!(text_of(rt, "settings-crumb").as_deref(), Some("Accounts"));
        wait_until(rt, |s| s.openai != Account::Checking && !s.account_busy);
    }

    #[test]
    fn settings_saves_an_api_key_through_sbx_and_forgets_it() {
        static STORED: Mutex<Option<String>> = Mutex::new(None);
        static SAVED: Mutex<Vec<String>> = Mutex::new(Vec::new());
        fn openai(_: &Path) -> Result<Option<String>, String> { Ok(STORED.lock().unwrap().clone()) }
        fn save(_: &Path, key: &str) -> Result<(), String> {
            SAVED.lock().unwrap().push(key.to_owned());
            *STORED.lock().unwrap() = Some("service".into());
            Ok(())
        }
        fn remove(_: &Path) -> Result<(), String> {
            *STORED.lock().unwrap() = None;
            Ok(())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { openai, save_key: save, remove_account: remove, ..offline() });
        wait_until(&mut rt, loaded);
        open_settings_checked(&mut rt);
        assert_eq!(text_of(&rt, "account-status").as_deref(), Some("Not set up. Codex starts signed out."));
        assert!(rt.find("account-key").is_none(), "no key field until Use API Key…");

        click(&mut rt, "account-use-key");
        assert!(rt.find("account-use-key").is_none() && rt.find("account-sign-in").is_none());
        rt.paste("  sk-test 123\n");
        settle(&mut rt);
        click(&mut rt, "account-key-save");
        assert!(rt.state.key_entry.is_none(), "the typed key is dropped as it goes to sbx");
        wait_until(&mut rt, |s| !s.account_busy && s.openai == Account::Stored("service".into()));
        assert_eq!(*SAVED.lock().unwrap(), ["sk-test 123"], "trimmed");
        assert_eq!(text_of(&rt, "account-status").as_deref(), Some("API key saved"));
        assert!(rt.find("account-key").is_none());

        click(&mut rt, "account-remove");
        wait_until(&mut rt, |s| !s.account_busy && s.openai == Account::Missing);
        assert!(rt.find("account-use-key").is_some(), "offers setup again");
        assert!(rt.find("account-error").is_none());
    }

    #[test]
    fn a_key_sbx_refuses_says_why_and_a_blank_one_isnt_sent() {
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        fn refuse(_: &Path, _: &str) -> Result<(), String> {
            CALLS.fetch_add(1, Ordering::SeqCst);
            Err("sbx secret set didn't work: error: keychain is locked".into())
        }
        let mut rt = launch_with((900.0, 600.0), Backend { save_key: refuse, ..offline() });
        wait_until(&mut rt, loaded);
        open_settings_checked(&mut rt);
        click(&mut rt, "account-use-key");
        rt.paste("   ");
        settle(&mut rt);
        click(&mut rt, "account-key-save");
        press(&mut rt, Key::Enter);
        assert_eq!(CALLS.load(Ordering::SeqCst), 0, "nothing to save");
        assert!(rt.state.key_entry.is_some());

        rt.paste("sk-test");
        press(&mut rt, Key::Enter);
        wait_until(&mut rt, |s| !s.account_busy && s.account_error.is_some());
        assert_eq!(CALLS.load(Ordering::SeqCst), 1);
        assert_eq!(text_of(&rt, "account-error").as_deref(), Some("sbx secret set didn't work: error: keychain is locked"));
        assert_eq!(rt.state.openai, Account::Missing);
    }

    #[test]
    fn a_key_left_unsaved_goes_with_esc_or_closing_settings() {
        let mut rt = runtime((900.0, 600.0));
        open_settings_checked(&mut rt);
        click(&mut rt, "account-use-key");
        rt.paste("sk-half-typed");
        press(&mut rt, Key::Escape);
        assert!(rt.state.key_entry.is_none(), "Esc in the field cancels the key");
        assert!(rt.state.settings_open, "and leaves Settings open");

        click(&mut rt, "account-use-key");
        rt.paste("sk-half-typed");
        settle(&mut rt);
        click(&mut rt, "settings-close");
        assert!(!rt.state.settings_open);
        assert!(rt.state.key_entry.is_none(), "closing Settings forgets it");
        click(&mut rt, "settings-button");
        assert_eq!(rt.state.settings_page, Page::Accounts, "Settings opens on the page it was left on");
        assert!(rt.find("account-key").is_none());

        click(&mut rt, "account-use-key");
        rt.paste("sk-half-typed");
        settle(&mut rt);
        click(&mut rt, "settings-nav-general");
        assert!(rt.find("account-status").is_none() && rt.find("settings-open-in-only").is_some(), "General shows");
        assert!(rt.state.key_entry.is_none(), "leaving Accounts forgets it too");
    }

    #[test]
    fn sign_in_with_chatgpt_runs_sbxs_sign_in_in_terminal() {
        let mut rt = runtime((900.0, 600.0));
        let dir = scripts_dir(&mut rt, "sign-in");
        open_settings_checked(&mut rt);
        click(&mut rt, "account-sign-in");
        let script = dir.join("Sign_in_to_OpenAI.command");
        assert_eq!(opened_paths(&mut rt), std::slice::from_ref(&script));
        let written = std::fs::read_to_string(&script).unwrap();
        assert!(written.contains("\n/opt/homebrew/bin/sbx secret set openai --oauth\n"), "{written}");
        assert!(written.contains("read _"), "stays open to show how it went: {written}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn coming_back_from_signing_in_checks_the_account_again() {
        static STORED: Mutex<Option<String>> = Mutex::new(None);
        fn openai(_: &Path) -> Result<Option<String>, String> { Ok(STORED.lock().unwrap().clone()) }
        let mut rt = launch_with((900.0, 600.0), Backend { openai, ..offline() });
        wait_until(&mut rt, loaded);
        open_settings_checked(&mut rt);
        assert_eq!(rt.state.openai, Account::Missing);
        rt.window_focus(false);
        settle(&mut rt);
        *STORED.lock().unwrap() = Some("oauth".into());
        rt.window_focus(true);
        wait_until(&mut rt, |s| s.openai == Account::Stored("oauth".into()));
        assert_eq!(text_of(&rt, "account-status").as_deref(), Some("Signed in with ChatGPT"));
    }

    #[test]
    fn new_sandbox_warns_only_while_codex_would_start_signed_out() {
        let mut rt = runtime((900.0, 600.0));
        wait_until(&mut rt, |s| s.openai == Account::Missing);
        open_new_sandbox(&mut rt);
        assert!(rt.find("new-signed-out").is_some());
        click(&mut rt, "new-cancel");

        let mut rt = launch_with((900.0, 600.0), Backend { openai: |_| Ok(Some("service".into())), ..offline() });
        wait_until(&mut rt, |s| loaded(s) && s.openai != Account::Checking);
        open_new_sandbox(&mut rt);
        assert!(rt.find("new-signed-out").is_none());

        let mut rt = launch_with((900.0, 600.0), Backend { openai: |_| Err("sbx secret ls didn't work".into()), ..offline() });
        wait_until(&mut rt, |s| loaded(s) && s.openai != Account::Checking);
        open_new_sandbox(&mut rt);
        assert!(rt.find("new-signed-out").is_none(), "not when sbx couldn't say");
    }

    /// Presses `label`'s card on Settings' Appearance page.
    fn click_scheme(rt: &mut Runtime<State>, label: &str) {
        let [x, y, w, h] = rt.elements().into_iter()
            .find(|e| e.path.contains("/settings-schemes/") && e.role == "radio" && e.label.as_deref() == Some(label))
            .unwrap_or_else(|| panic!("no {label} card")).rect;
        rt.pointer_down(x + w / 2.0, y + h / 2.0);
        rt.pointer_up(x + w / 2.0, y + h / 2.0);
        settle(rt);
    }

    #[test]
    fn appearance_picks_light_or_dark_and_keeps_it() {
        let mut rt = runtime((900.0, 600.0));
        assert_eq!(rt.state.scheme, Scheme::System, "as macOS is, to start");
        click(&mut rt, "settings-button");
        click(&mut rt, "settings-nav-appearance");
        assert_eq!(text_of(&rt, "settings-crumb").as_deref(), Some("Appearance"));
        // The chosen card has the focus colour's border, in the colours now showing (macOS is
        // dark in these tests).
        let checked = |rt: &Runtime<State>| {
            let focus = Kit::neutral(rt.state.scheme.dark(true)).c.border_focus;
            rt.elements().into_iter()
                .filter(|e| e.path.contains("/settings-schemes/") && e.role == "radio" && e.border_color == Some(focus))
                .filter_map(|e| e.label).collect::<Vec<_>>()
        };
        assert_eq!(checked(&rt), ["System"]);

        click_scheme(&mut rt, "Light");
        assert_eq!(rt.state.scheme, Scheme::Light);
        assert_eq!(rt.state.prefs.get::<Scheme>("color_scheme"), Some(Scheme::Light), "saved");
        assert_eq!(checked(&rt), ["Light"]);
        click_scheme(&mut rt, "Dark");
        assert_eq!(rt.state.scheme, Scheme::Dark);
        assert_eq!(rt.state.prefs.get::<Scheme>("color_scheme"), Some(Scheme::Dark));
    }

    #[test]
    fn a_saved_color_scheme_is_used_from_launch() {
        fn dark_saved() -> Prefs {
            let mut prefs = Prefs::memory();
            Scheme::Dark.save(&mut prefs);
            prefs
        }
        let rt = launch_with((900.0, 600.0), Backend { prefs: dark_saved, ..offline() });
        assert_eq!(rt.state.scheme, Scheme::Dark);
    }
}
