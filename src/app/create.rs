//! The New Sandbox form: opening it, picking its folders, and creating the sandbox.

use super::*;

/// New Sandbox: opens the form, with the name field focused. Not again while it's open: ⌘N comes
/// from the menu bar, past the dialog, and a new form would lose track of a create under way.
pub(super) fn new_sandbox(s: &mut State, tx: &mut Tx) {
    if !menu::enabled(s).new_sandbox {
        return;
    }
    s.modal = Modal::NewSandbox(Draft::new(s.host));
    tx.focus("new-name", false);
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

/// Create: runs `sbx create` for the form, then lists the sandboxes so the new one can be
/// selected. Does nothing while the form is incomplete or already creating, so a double-click
/// creates once. An env file sbx would refuse stops it too, and is shown, More options opening
/// for it if it's closed.
pub(super) fn create(s: &mut State, tx: &mut Tx) {
    if !matches!(s.cli, Cli::Ready { .. }) {
        return;
    }
    // Read again, as sbx is about to: the files may have changed since they were added.
    let check = s.backend.env_file;
    if let Some(draft) = s.draft_mut().filter(|d| !d.creating) {
        draft.recheck_env_files(check);
        if !draft.env_files_ok() {
            draft.more = true;
            tx.scroll_into_view("new-env-files");
            return;
        }
    }
    let Cli::Ready { path, .. } = &s.cli else {
        return;
    };
    let Some(request) = s.draft().and_then(|draft| draft.to_create(rows(s))) else {
        return;
    };
    let (create, path) = (s.backend.create, path.clone());
    if let Some(draft) = s.draft_mut() {
        draft.creating = true;
        draft.error = None;
    }
    let work = move || {
        let made = create(&path, &request);
        (request.name, made)
    };
    if let Err(message) = in_background(s, "sbx create", work, created)
        && let Some(draft) = s.draft_mut()
    {
        draft.creating = false;
        draft.error = Some(message);
    }
}

/// What a Create came back with: the name it tried, and whether `sbx create` made it.
pub(super) type Created = (String, Result<(), String>);

/// A created sandbox is listed: a listing starts now, newer than any still out, and its answer
/// closes the form and selects the sandbox ([`finish_create`]). A failure keeps the form for
/// another try, and lists again, so a sandbox made elsewhere under that name shows as taken.
pub(super) fn created(s: &mut State, (name, made): Created, tx: &mut Tx) {
    match made {
        Ok(()) => s.created = Some(name),
        Err(message) => {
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
    s.selected = Some(name.clone());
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
            let checked = (s.backend.env_file)(&file);
            if let Some(draft) = s.draft_mut().filter(|d| !d.creating) {
                draft.add_env_file(file, checked)
            }
        }
        Ok(None) => {}
        Err(e) => eprintln!("pail: the file picker failed: {}", e.0),
    });
}

/// Cancel, Esc or a click outside the form, except while `sbx create` runs.
pub(super) fn cancel_new_sandbox(s: &mut State) {
    if s.draft().is_some() {
        s.modal.close()
    }
}
