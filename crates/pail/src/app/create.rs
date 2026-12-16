//! The New Sandbox form: opening it, picking its folders, and creating the sandbox.

use super::*;
use crate::ui::new_sandbox::EnvFilesRead;

/// New Sandbox: opens the form, with the name field focused. Not again while it's open: ⌘N comes
/// from the menu bar, past the dialog, and a new form would lose track of a create under way.
pub(super) fn new_sandbox(s: &mut State, tx: &mut Tx) {
    if !menu::enabled(s).new_sandbox {
        return;
    }
    let mut draft = Draft::new(s.host);
    draft.destination = s
        .combined()
        .then_some(s.filters.source.unwrap_or(Source::Mac));
    if matches!(draft.destination, None | Some(Source::Mac)) {
        tx.focus("new-name", false);
    }
    s.modal = Modal::NewSandbox(draft);
}

/// Finds this Mac's CPUs and memory, which New Sandbox needs to check what's typed, once at launch.
pub(super) fn find_host(s: &mut State) {
    let host = s.backend.host;
    let found = |s: &mut State, found: Host, _: &mut Tx| {
        s.host = found;
        // A form opened before the answer.
        if let Some(draft) = s.draft_mut() {
            draft.host = found
        }
    };
    if let Err(message) = in_background(s, "sysctl", host, found) {
        eprintln!("pail: {message}")
    }
}

/// Create: reads the env files again, as sbx is about to, since they may have changed since they
/// were added, then runs `sbx create` for the form, then lists the sandboxes so the new one can be
/// selected, all off the UI thread. Does nothing while the form is incomplete or already
/// creating, so a double-click creates once.
pub(super) fn create(s: &mut State, _: &mut Tx) {
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let Some(request) = s.draft().and_then(|draft| draft.to_create(rows(s))) else {
        return;
    };
    let (create, check, path) = (s.backend.create, s.backend.env_file, path.clone());
    if let Some(draft) = s.draft_mut() {
        draft.creating = true;
        draft.error = None;
    }
    let work = move || {
        let read: EnvFilesRead = request
            .env_files
            .iter()
            .map(|file| (file.clone(), check(file)))
            .collect();
        let added_once = read
            .iter()
            .enumerate()
            .all(|(i, (file, _))| !read[..i].iter().any(|(other, _)| other == file));
        let made = (added_once && read.iter().all(|(_, checked)| checked.is_ok()))
            .then(|| create(&path, &request));
        (request.name, read, made)
    };
    if let Err(message) = in_background(s, "sbx create", work, created)
        && let Some(draft) = s.draft_mut()
    {
        draft.creating = false;
        draft.error = Some(message);
    }
}

/// What a Create came back with: the name it tried, what its env files said, and whether `sbx
/// create` made it, if it ran: not for an env file sbx would refuse.
pub(super) type Created = (String, EnvFilesRead, Option<Result<(), String>>);

/// A created sandbox is listed: a listing starts now, newer than any still out, and its answer
/// closes the form and selects the sandbox ([`finish_create`]). A failure keeps the form for
/// another try, and lists again, so a sandbox made elsewhere under that name shows as taken. An
/// env file that stopped it is shown, More options opening for it if it's closed.
pub(super) fn created(s: &mut State, (name, read, made): Created, tx: &mut Tx) {
    if let Some(draft) = s.draft_mut() {
        draft.env_files_read(&read)
    }
    match made {
        None => {
            if let Some(draft) = s.draft_mut() {
                draft.creating = false;
                draft.more = true;
            }
            tx.scroll_into_view("new-env-files");
            return;
        }
        Some(Ok(())) => s.created = Some(name),
        Some(Err(message)) => {
            if let Some(draft) = s.draft_mut() {
                draft.creating = false;
                draft.error = Some(message);
            }
            tx.focus("new-name", false);
        }
    }
    start_list(s);
}

/// After the listing that follows a create: closes the form and selects the new sandbox, returning
/// its name to scroll to.
pub(super) fn finish_create(s: &mut State) -> Option<String> {
    let name = s.created.take()?;
    // Closed outright: the form is still waiting on this create.
    if s.draft().is_some() {
        s.modal = Modal::None
    }
    s.search = TextEdit::default();
    s.hosts_collapsed = false;
    s.filters = Filters::default();
    s.selection_lost = false;
    s.selected = Some(Selection::Local(name.clone()));
    Some(name)
}

/// The native folder picker, starting beside the folder already chosen, if any. Cancelling it
/// leaves the form as it was.
pub(super) fn choose_folder(s: &mut State, tx: &mut Tx) {
    let options = FileDialogOptions {
        title: "Choose a Folder for the New Sandbox".into(),
        directory: s
            .draft()
            .and_then(|draft| draft.folder.as_deref())
            .and_then(Path::parent)
            .map(Path::to_path_buf),
        ..FileDialogOptions::new()
    };
    tx.open_folder(options, |s: &mut State, answer, _| match answer {
        Ok(Some(folder)) => {
            let repo = (s.backend.is_repo)(&folder);
            if let Some(draft) = s.draft_mut() {
                draft.choose(folder);
                draft.repo = repo;
            }
        }
        Ok(None) => {}
        Err(e) => eprintln!("pail: the folder picker failed: {}", e.0),
    });
}

/// Add Folder…: the native folder picker, starting beside the last extra folder, or the
/// workspace. The folder chosen is added read-only; cancelling adds nothing.
pub(super) fn add_folder(s: &mut State, tx: &mut Tx) {
    let beside = s.draft().and_then(|draft| {
        draft
            .folders
            .last()
            .map(|f| f.path.as_path())
            .or(draft.folder.as_deref())
    });
    let options = FileDialogOptions {
        title: "Choose a Folder to Add to the New Sandbox".into(),
        directory: beside.and_then(Path::parent).map(Path::to_path_buf),
        ..FileDialogOptions::new()
    };
    tx.open_folder(options, |s: &mut State, answer, _| match answer {
        Ok(Some(folder)) => {
            if let Some(draft) = s.draft_mut().filter(|d| !d.creating) {
                draft.add_folder(folder)
            }
        }
        Ok(None) => {}
        Err(e) => eprintln!("pail: the folder picker failed: {}", e.0),
    });
}

/// Add Env File…: the native file picker, starting in the workspace, where a project's `.env`
/// usually is. The file chosen is read for what it sets; cancelling adds nothing.
pub(super) fn add_env_file(s: &mut State, tx: &mut Tx) {
    let beside = s.draft().and_then(|draft| {
        draft
            .env_files
            .last()
            .and_then(|f| f.path.parent())
            .or(draft.folder.as_deref())
    });
    let options = FileDialogOptions {
        title: "Choose an Env File for the New Sandbox".into(),
        directory: beside.map(Path::to_path_buf),
        ..FileDialogOptions::new()
    };
    tx.open_file(options, |s: &mut State, answer, _| match answer {
        Ok(Some(file)) => {
            if let Some(draft) = s.draft_mut().filter(|d| !d.creating) {
                draft.add_env_file(file.clone());
                read_env_files(s, vec![file]);
            }
        }
        Ok(None) => {}
        Err(e) => eprintln!("pail: the file picker failed: {}", e.0),
    });
}

/// Reads env files off the UI thread, since one can be slow to read, on a network volume say,
/// then shows what each says in the form, unless it's creating by then: Create reads them itself.
pub(super) fn read_env_files(s: &mut State, paths: Vec<PathBuf>) {
    if paths.is_empty() {
        return;
    }
    let check = s.backend.env_file;
    let work = {
        let paths = paths.clone();
        move || -> EnvFilesRead { paths.into_iter().map(|p| (p.clone(), check(&p))).collect() }
    };
    let apply = |s: &mut State, read: EnvFilesRead, _: &mut Tx| {
        if let Some(draft) = s.draft_mut().filter(|d| !d.creating) {
            draft.env_files_read(&read)
        }
    };
    if let Err(message) = in_background(s, "read env files", work, apply) {
        let read: EnvFilesRead = paths
            .into_iter()
            .map(|p| (p, Err(message.clone())))
            .collect();
        if let Some(draft) = s.draft_mut() {
            draft.env_files_read(&read)
        }
    }
}

/// Cancel, Esc or a click outside the form, except while `sbx create` runs.
pub(super) fn cancel_new_sandbox(s: &mut State) {
    if s.draft().is_some() {
        s.modal.close()
    }
}
