//! The New Sandbox form and creating a sandbox.

use super::*;

#[test]
fn new_sandbox_opens_an_empty_form_with_the_name_focused() {
    let mut rt = runtime((900.0, 600.0));
    open_new_sandbox(&mut rt);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.path.contains("new-sandbox-dialog")),
        "the form opens as a dialog"
    );
    assert_eq!(
        text_of(&rt, "new-folder/value").as_deref(),
        Some("No folder chosen")
    );
    assert_eq!(
        text_of(&rt, "new-agent-picker/segment0/label").as_deref(),
        Some("Codex")
    );
    assert_eq!(rt.state.draft().unwrap().agent, Agent::Codex);
    assert!(
        rt.find("new-command").is_none(),
        "no command until there's a name and a folder"
    );
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("Enter a name.")),
        "an empty name isn't an error yet"
    );

    rt.paste("my-box");
    settle(&mut rt);
    assert_eq!(
        rt.state.draft().unwrap().name.text,
        "my-box",
        "typing goes straight to the name"
    );
    assert_shows(&rt, &samples()[0]);
}

#[test]
fn cancelling_the_folder_picker_leaves_the_form_as_it_was() {
    let mut rt = runtime((900.0, 600.0));
    open_new_sandbox(&mut rt);
    rt.paste("my-box");
    settle(&mut rt);
    choose_in(&mut rt, None);
    assert!(rt.state.draft().is_some());
    assert_eq!(rt.state.draft().unwrap().name.text, "my-box");
    assert_eq!(
        text_of(&rt, "new-folder/value").as_deref(),
        Some("No folder chosen")
    );
    assert!(rt.file_dialog().is_none());
}

#[test]
fn a_folder_with_spaces_fills_in_the_form() {
    let mut rt = runtime((900.0, 600.0));
    open_new_sandbox(&mut rt);
    choose_in(&mut rt, Some("/Users/dev/code/My Website"));
    assert_eq!(
        text_of(&rt, "new-folder/value").as_deref(),
        Some("/Users/dev/code/My Website"),
        "the full path"
    );
    assert_eq!(
        rt.state.draft().unwrap().name.text,
        "codex-my-website",
        "an empty name takes the suggestion"
    );
    assert_eq!(
        text_of(&rt, "new-command/content/value").as_deref(),
        Some("sbx create --name codex-my-website codex '/Users/dev/code/My Website'")
    );
    assert_shows(&rt, &samples()[0]);
}

#[test]
fn a_name_typed_first_is_kept_when_a_folder_is_chosen() {
    let mut rt = runtime((900.0, 600.0));
    open_new_sandbox(&mut rt);
    rt.paste("my-box");
    settle(&mut rt);
    choose_in(&mut rt, Some("/Users/dev/code/site"));
    assert_eq!(rt.state.draft().unwrap().name.text, "my-box");
    assert_eq!(
        text_of(&rt, "new-command/content/value").as_deref(),
        Some("sbx create --name my-box codex /Users/dev/code/site")
    );
}

#[test]
fn the_name_is_checked() {
    let mut rt = runtime((900.0, 600.0));
    open_new_sandbox(&mut rt);
    choose_in(&mut rt, Some("/Users/dev/code/site"));
    rt.update(|s, _| s.draft_mut().unwrap().name = rune::TextEdit::new("codex-pail"));
    settle(&mut rt);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some("A sandbox named codex-pail already exists."))
    );
    assert_eq!(
        text_of(&rt, "new-command/content/value").as_deref(),
        Some("sbx create --name codex-pail codex /Users/dev/code/site")
    );
}

#[test]
fn choose_picks_another_folder_starting_beside_the_first() {
    let mut rt = runtime((900.0, 600.0));
    open_new_sandbox(&mut rt);
    choose_in(&mut rt, Some("/Users/dev/code/one"));
    click(&mut rt, "new-choose");
    let (_, options) = rt.file_dialog().expect("the folder picker is open again");
    assert_eq!(
        options.directory.as_deref(),
        Some(Path::new("/Users/dev/code"))
    );
    rt.resolve_file_dialog(Some("/Users/dev/code/two".into()))
        .unwrap();
    settle(&mut rt);
    assert_eq!(
        text_of(&rt, "new-folder/value").as_deref(),
        Some("/Users/dev/code/two")
    );
    assert_eq!(
        rt.state.draft().unwrap().name.text,
        "codex-two",
        "an untouched suggestion follows the folder"
    );
}

#[test]
fn cancel_esc_or_a_click_outside_closes_the_form_and_runs_nothing() {
    let mut rt = runtime((900.0, 600.0));
    open_new_sandbox(&mut rt);
    click(&mut rt, "new-cancel");
    assert!(!rt.state.draft().is_some());
    assert_shows(&rt, &samples()[0]);

    open_new_sandbox(&mut rt);
    choose_in(&mut rt, Some("/Users/dev/code/site"));
    click(&mut rt, "new-name");
    press(&mut rt, Key::Escape);
    assert!(
        !rt.state.draft().is_some(),
        "Esc closes it, even from the name field"
    );
    assert_shows(&rt, &samples()[0]);

    open_new_sandbox(&mut rt);
    assert_eq!(
        rt.state.draft().unwrap().name.text,
        "",
        "a reopened form starts empty"
    );
    click(&mut rt, &samples()[2].name);
    assert!(
        !rt.state.draft().is_some(),
        "a click outside the dialog closes it"
    );
    assert_shows(&rt, &samples()[0]);
    assert_eq!(
        rt.state.inventory.sandboxes().len(),
        samples().len(),
        "nothing was created"
    );
}

#[test]
fn create_runs_sbx_and_selects_the_new_sandbox() {
    static MADE: Mutex<Vec<(String, String, PathBuf)>> = Mutex::new(Vec::new());
    fn create(_: &Path, request: &Request) -> Result<(), String> {
        MADE.lock().unwrap().push((
            request.name.clone(),
            request.agent.clone(),
            request.workspace.clone(),
        ));
        Ok(())
    }
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        Ok(samples()
            .into_iter()
            .chain(
                MADE.lock()
                    .unwrap()
                    .iter()
                    .map(|(name, _, folder)| made(name, folder)),
            )
            .collect())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list,
            create,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_new_sandbox(&mut rt);
    choose_in(&mut rt, Some("/Users/dev/code/My Website"));
    click(&mut rt, "new-create");
    wait_until(&mut rt, |s| !s.draft().is_some());

    let folder = Path::new("/Users/dev/code/My Website");
    assert_eq!(
        *MADE.lock().unwrap(),
        [(
            "codex-my-website".to_owned(),
            "codex".to_owned(),
            folder.to_path_buf()
        )]
    );
    assert!(
        rt.find("codex-my-website").is_some(),
        "the new sandbox is listed"
    );
    assert_shows(&rt, &made("codex-my-website", folder));
}

#[test]
fn more_options_starts_closed_and_changes_nothing_by_being_opened() {
    static MADE: Mutex<Vec<(String, String, PathBuf)>> = Mutex::new(Vec::new());
    fn create(_: &Path, request: &Request) -> Result<(), String> {
        MADE.lock().unwrap().push((
            request.name.clone(),
            request.agent.clone(),
            request.workspace.clone(),
        ));
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: list_samples,
            create,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_new_sandbox(&mut rt);
    choose_in(&mut rt, Some("/Users/dev/code/site"));
    assert!(!rt.state.draft().unwrap().more, "it starts closed");
    assert_eq!(
        text_of(&rt, "new-more/trigger/title").as_deref(),
        Some("More options")
    );

    click(&mut rt, "new-more/trigger");
    assert!(rt.state.draft().unwrap().more, "a click opens it");
    assert_eq!(
        text_of(&rt, "new-command/content/value").as_deref(),
        Some("sbx create --name codex-site codex /Users/dev/code/site"),
        "opening it changes nothing in the command"
    );
    click(&mut rt, "new-more/trigger");
    assert!(!rt.state.draft().unwrap().more, "and another closes it");
    click(&mut rt, "new-more/trigger");

    click(&mut rt, "new-create");
    wait_until(&mut rt, |s| !s.draft().is_some_and(|d| d.creating));
    assert_eq!(
        *MADE.lock().unwrap(),
        [(
            "codex-site".to_owned(),
            "codex".to_owned(),
            PathBuf::from("/Users/dev/code/site")
        )],
        "the same create as with it closed"
    );
}

#[test]
fn a_double_click_or_return_while_creating_creates_once() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    static GO: Mutex<()> = Mutex::new(());
    fn create(_: &Path, _: &Request) -> Result<(), String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        drop(GO.lock());
        Ok(())
    }
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        let created = (CALLS.load(Ordering::SeqCst) > 0)
            .then(|| made("my-box", Path::new("/Users/dev/code/site")));
        Ok(samples().into_iter().chain(created).collect())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list,
            create,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_new_sandbox(&mut rt);
    rt.paste("my-box");
    choose_in(&mut rt, Some("/Users/dev/code/site"));

    let go = GO.lock().unwrap();
    click(&mut rt, "new-create");
    click(&mut rt, "new-create");
    rt.update(create_from_menu_or_return);
    settle(&mut rt);
    assert!(rt.state.draft().is_some_and(|d| d.creating));
    rt.update(new_sandbox);
    settle(&mut rt);
    assert!(
        rt.state.draft().is_some_and(|d| d.creating)
            && rt.state.draft().unwrap().name.text == "my-box",
        "⌘N doesn't replace the form while it creates"
    );

    press(&mut rt, Key::Escape);
    click(&mut rt, "new-cancel");
    click(&mut rt, &samples()[2].name);
    assert!(
        rt.state.draft().is_some(),
        "it can't be closed while sbx create runs"
    );

    drop(go);
    wait_until(&mut rt, |s| !s.draft().is_some());
    assert_eq!(CALLS.load(Ordering::SeqCst), 1, "created once");
    assert_eq!(rt.state.selected.as_deref(), Some("my-box"));
}

/// sbx can stop answering while it creates, so no listing follows. The form closes anyway rather
/// than say Creating… for good.
#[test]
fn a_create_that_finishes_after_sbx_stops_answering_closes_the_form() {
    static GO: Mutex<()> = Mutex::new(());
    fn create(_: &Path, _: &Request) -> Result<(), String> {
        drop(GO.lock());
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            create,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_new_sandbox(&mut rt);
    rt.paste("my-box");
    choose_in(&mut rt, Some("/Users/dev/code/site"));

    let go = GO.lock().unwrap();
    click(&mut rt, "new-create");
    assert!(rt.state.draft().is_some_and(|d| d.creating));
    rt.update(|s, _| {
        s.cli = Cli::Failed {
            message: "sbx version didn't finish".into(),
        }
    });
    drop(go);
    wait_until(&mut rt, |s| s.draft().is_none());
    assert_eq!(rt.state.selected.as_deref(), Some("my-box"));
}

#[test]
fn a_name_collision_keeps_the_form_for_another_try() {
    static TRIED: Mutex<Vec<String>> = Mutex::new(Vec::new());
    fn create(_: &Path, request: &Request) -> Result<(), String> {
        let name = &request.name;
        TRIED.lock().unwrap().push(name.clone());
        if name == "codex-site" {
            return Err("error: sandbox 'codex-site' already exists; connect to the existing sandbox\n  try: sbx run --name codex-site".into());
        }
        Ok(())
    }
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        // codex-site was made in Terminal after Pail's first listing, so trying it fails; any
        // other name tried was made by Pail.
        let made_since = TRIED
            .lock()
            .unwrap()
            .iter()
            .map(|n| made(n, Path::new("/Users/dev/code/site")))
            .collect::<Vec<_>>();
        Ok(samples().into_iter().chain(made_since).collect())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list,
            create,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_new_sandbox(&mut rt);
    choose_in(&mut rt, Some("/Users/dev/code/site"));
    click(&mut rt, "new-create");
    wait_until(&mut rt, |s| {
        !s.draft().is_some_and(|d| d.creating)
            && s.inventory
                .sandboxes()
                .iter()
                .any(|r| r.name == "codex-site")
    });

    assert!(rt.state.draft().is_some(), "the form stays up");
    assert_eq!(rt.state.draft().unwrap().name.text, "codex-site");
    assert_eq!(
        rt.state.draft().unwrap().folder.as_deref(),
        Some(Path::new("/Users/dev/code/site"))
    );
    let shown = |rt: &Runtime<State>, t: &str| {
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref().is_some_and(|x| x.contains(t)))
    };
    assert!(
        shown(&rt, "Couldn't create the sandbox")
            && shown(&rt, "already exists; connect to the existing sandbox"),
        "sbx's error is shown"
    );
    assert!(
        shown(&rt, "A sandbox named codex-site already exists."),
        "the refreshed list marks the name taken"
    );
    assert_eq!(
        rt.state.selected.as_deref(),
        Some(LONG_NAME),
        "the selection is untouched"
    );

    click(&mut rt, "new-create");
    assert_eq!(
        TRIED.lock().unwrap().len(),
        1,
        "Create waits for a name that's free"
    );
    rt.update(|s, _| s.draft_mut().unwrap().name = rune::TextEdit::new("my-site"));
    settle(&mut rt);
    click(&mut rt, "new-create");
    wait_until(&mut rt, |s| !s.draft().is_some());
    assert_eq!(*TRIED.lock().unwrap(), ["codex-site", "my-site"]);
    assert_eq!(rt.state.selected.as_deref(), Some("my-site"));
}

#[test]
fn create_waits_for_a_name_and_a_folder() {
    static CALLS: AtomicUsize = AtomicUsize::new(0);
    fn create(_: &Path, _: &Request) -> Result<(), String> {
        CALLS.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: list_samples,
            create,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_new_sandbox(&mut rt);
    click(&mut rt, "new-create");
    rt.paste("my-box");
    settle(&mut rt);
    click(&mut rt, "new-create");
    press(&mut rt, Key::Enter);
    rt.update(|s, _| s.draft_mut().unwrap().name = rune::TextEdit::new("bad name"));
    rt.update(|s, _| s.draft_mut().unwrap().choose("/Users/dev/code/site".into()));
    settle(&mut rt);
    click(&mut rt, "new-create");
    assert_eq!(CALLS.load(Ordering::SeqCst), 0);
    assert!(rt.state.draft().is_some() && !rt.state.draft().is_some_and(|d| d.creating));
}

#[test]
fn new_sandbox_waits_for_the_cli() {
    let mut rt = launch((900.0, 600.0), || Cli::Missing);
    wait_for(&mut rt, |cli| *cli == Cli::Missing);
    assert!(rt.find("new-sandbox-button").is_none());
    rt.update(new_sandbox);
    settle(&mut rt);
    assert!(
        !rt.state.draft().is_some(),
        "⌘N does nothing without the CLI"
    );
}

#[test]
fn new_sandbox_says_only_when_the_agent_picked_has_no_account() {
    let mut rt = runtime((900.0, 600.0));
    wait_until(&mut rt, |s| account(s, Service::OpenAi) == Account::Missing);
    open_new_sandbox(&mut rt);
    assert!(
        text_of(&rt, "new-signed-out")
            .is_some_and(|t| t.starts_with("Codex will start signed out"))
    );
    click(&mut rt, "new-cancel");

    // OpenAI set up, Anthropic not.
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            accounts: |_| Ok(sbx::Accounts::from([(Service::OpenAi, "service".into())])),
            ..offline()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && s.accounts != Accounts::Checking);
    open_new_sandbox(&mut rt);
    assert!(rt.find("new-signed-out").is_none(), "Codex has its account");
    click(&mut rt, "new-agent-picker/segment1");
    assert!(
        text_of(&rt, "new-signed-out").is_some_and(|t| t.contains("/login")),
        "Claude Code can sign in itself, and it says how"
    );

    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            accounts: |_| Err("sbx secret ls didn't work".into()),
            ..offline()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && s.accounts != Accounts::Checking);
    open_new_sandbox(&mut rt);
    assert!(
        rt.find("new-signed-out").is_none(),
        "not when sbx couldn't say"
    );
}

#[test]
fn picking_shell_creates_a_sandbox_with_no_agent_and_no_account_to_set_up() {
    static MADE: Mutex<Vec<Request>> = Mutex::new(Vec::new());
    fn create(_: &Path, request: &Request) -> Result<(), String> {
        MADE.lock().unwrap().push(request.clone());
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            create,
            // No accounts at all: a shell needs none.
            accounts: |_| Ok(sbx::Accounts::new()),
            ..offline()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && s.accounts != Accounts::Checking);
    open_new_sandbox(&mut rt);
    choose_in(&mut rt, Some("/Users/dev/code/site"));
    assert!(
        rt.find("new-signed-out").is_some(),
        "Codex would start signed out"
    );

    click(&mut rt, "new-agent-picker/segment2");
    assert_eq!(rt.state.draft().unwrap().agent, Agent::Shell);
    assert!(rt.find("new-signed-out").is_none());
    assert_eq!(
        text_of(&rt, "new-shell-about").as_deref(),
        Some("No agent: Open gives you a bash shell in the workspace.")
    );
    assert_eq!(
        text_of(&rt, "new-command/content/value").as_deref(),
        Some("sbx create --name shell-site shell /Users/dev/code/site")
    );
    click(&mut rt, "new-create");
    wait_until(&mut rt, |s| s.draft().is_none());
    assert_eq!(MADE.lock().unwrap()[0].agent, "shell");
}

#[test]
fn picking_claude_code_creates_a_claude_sandbox_named_for_it() {
    static MADE: Mutex<Vec<Request>> = Mutex::new(Vec::new());
    fn create(_: &Path, request: &Request) -> Result<(), String> {
        MADE.lock().unwrap().push(request.clone());
        Ok(())
    }
    fn list(_: &Path) -> Result<Vec<Sandbox>, String> {
        let made = MADE
            .lock()
            .unwrap()
            .iter()
            .map(|r| Sandbox {
                name: r.name.clone(),
                status: "running".into(),
                agent: r.agent.clone(),
                workspaces: vec![r.workspace.display().to_string()],
                ..Sandbox::default()
            })
            .collect::<Vec<_>>();
        Ok(samples().into_iter().chain(made).collect())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list,
            create,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_new_sandbox(&mut rt);
    assert_eq!(
        rt.state.draft().unwrap().agent,
        Agent::Codex,
        "Codex to begin with"
    );
    choose_in(&mut rt, Some("/Users/dev/code/site"));
    click(&mut rt, "new-agent-picker/segment1");
    assert_eq!(
        rt.state.draft().unwrap().name.text,
        "claude-site",
        "the suggestion follows the agent"
    );
    assert_eq!(
        text_of(&rt, "new-command/content/value").as_deref(),
        Some("sbx create --name claude-site claude /Users/dev/code/site")
    );
    click(&mut rt, "new-create");
    wait_until(&mut rt, |s| !s.draft().is_some());
    assert_eq!(MADE.lock().unwrap()[0].agent, "claude");
    assert_eq!(
        text_of(&rt, "detail-agent/value").as_deref(),
        Some("Claude Code"),
        "the card names the agent"
    );
}

#[test]
fn extra_folders_are_added_set_and_removed_before_create_passes_them() {
    static MADE: Mutex<Vec<Request>> = Mutex::new(Vec::new());
    fn create(_: &Path, request: &Request) -> Result<(), String> {
        MADE.lock().unwrap().push(request.clone());
        Ok(())
    }
    let mut rt = launch_with(
        // Tall enough to show every row without scrolling.
        (900.0, 900.0),
        Backend {
            check: sample_ready,
            list: list_samples,
            create,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_new_sandbox(&mut rt);
    choose_in(&mut rt, Some("/Users/dev/code/site"));
    click(&mut rt, "new-more/trigger");

    // The first starts beside the workspace, the rest beside the folder added before.
    let starts = ["/Users/dev/code", "/Users/dev", "/Users/dev"];
    let folders = ["/Users/dev/My Docs", "/Users/dev/out", "/Users/dev/gone"];
    for (folder, start) in folders.into_iter().zip(starts) {
        click(&mut rt, "new-add-folder");
        let (_, options) = rt.file_dialog().expect("the folder picker is open");
        assert_eq!(options.directory.as_deref(), Some(Path::new(start)));
        rt.resolve_file_dialog(Some(folder.into())).unwrap();
        settle(&mut rt);
    }
    assert_eq!(
        text_of(&rt, "new-extra-1/value").as_deref(),
        Some("/Users/dev/out")
    );
    click(&mut rt, "new-extra-mode-1/segment1");
    click(&mut rt, "new-extra-remove-2");
    assert_eq!(
        text_of(&rt, "new-command/content/value").as_deref(),
        Some(
            "sbx create --name codex-site codex /Users/dev/code/site '/Users/dev/My Docs:ro' /Users/dev/out"
        )
    );

    // Closing More options keeps the folders.
    click(&mut rt, "new-more/trigger");
    click(&mut rt, "new-create");
    wait_until(&mut rt, |s| !s.draft().is_some_and(|d| d.creating));
    assert_eq!(
        MADE.lock().unwrap().as_slice(),
        [Request {
            name: "codex-site".into(),
            agent: Agent::Codex.id().into(),
            workspace: "/Users/dev/code/site".into(),
            folders: vec![
                sandbox::Folder {
                    path: "/Users/dev/My Docs".into(),
                    read_only: true,
                },
                sandbox::Folder {
                    path: "/Users/dev/out".into(),
                    read_only: false,
                },
            ],
            clone: false,
            cpus: None,
            memory_mib: None,
            env_files: Vec::new(),
        }]
    );
}

#[test]
fn clone_mode_is_offered_only_for_a_git_repository() {
    static MADE: Mutex<Vec<Request>> = Mutex::new(Vec::new());
    fn create(_: &Path, request: &Request) -> Result<(), String> {
        MADE.lock().unwrap().push(request.clone());
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 600.0),
        Backend {
            check: sample_ready,
            list: list_samples,
            create,
            is_repo: |folder| folder.ends_with("repo"),
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_new_sandbox(&mut rt);
    click(&mut rt, "new-more/trigger");
    choose_in(&mut rt, Some("/Users/dev/code/notes"));
    click(&mut rt, "new-clone");
    assert!(
        !rt.state.draft().unwrap().clone,
        "not for a folder that isn't a repository"
    );

    choose_in(&mut rt, Some("/Users/dev/code/repo"));
    click(&mut rt, "new-clone");
    assert_eq!(
        text_of(&rt, "new-command/content/value").as_deref(),
        Some("sbx create --name codex-repo --clone codex /Users/dev/code/repo")
    );
    assert!(
        rt.elements().iter().any(|e| e
            .text
            .as_deref()
            .is_some_and(|t| t.contains("git fetch sandbox-codex-repo"))),
        "it says how to bring the agent's commits over"
    );

    // Another folder that isn't a repository leaves clone mode out, and a repository brings it back.
    choose_in(&mut rt, Some("/Users/dev/code/notes"));
    assert_eq!(
        text_of(&rt, "new-command/content/value").as_deref(),
        Some("sbx create --name codex-notes codex /Users/dev/code/notes")
    );
    choose_in(&mut rt, Some("/Users/dev/code/repo"));
    click(&mut rt, "new-create");
    wait_until(&mut rt, |s| !s.draft().is_some_and(|d| d.creating));
    assert_eq!(
        MADE.lock().unwrap().as_slice(),
        [Request {
            name: "codex-repo".into(),
            agent: Agent::Codex.id().into(),
            workspace: "/Users/dev/code/repo".into(),
            folders: Vec::new(),
            clone: true,
            cpus: None,
            memory_mib: None,
            env_files: Vec::new(),
        }]
    );
}

#[test]
fn cpus_and_memory_are_checked_against_this_mac_before_create_passes_them() {
    static MADE: Mutex<Vec<Request>> = Mutex::new(Vec::new());
    fn create(_: &Path, request: &Request) -> Result<(), String> {
        MADE.lock().unwrap().push(request.clone());
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 900.0),
        Backend {
            check: sample_ready,
            list: list_samples,
            create,
            ..offline()
        },
    );
    wait_until(&mut rt, |s| loaded(s) && s.host == SAMPLE_HOST);
    open_new_sandbox(&mut rt);
    choose_in(&mut rt, Some("/Users/dev/code/site"));
    click(&mut rt, "new-more/trigger");
    assert!(
        rt.elements().iter().any(|e| e.text.as_deref()
            == Some(
                "Leave them empty for sbx's defaults: all 8 CPUs, and 8 GB of this Mac's 16 GB."
            )),
        "it says what sbx gives when they're empty"
    );

    click(&mut rt, "new-cpus-input");
    rt.paste("12");
    click(&mut rt, "new-memory-input");
    rt.paste("0.25");
    settle(&mut rt);
    let shown =
        |rt: &Runtime<State>, t: &str| rt.elements().iter().any(|e| e.text.as_deref() == Some(t));
    assert!(shown(&rt, "Use 1 to 8."), "more CPUs than the Mac has");
    assert!(
        shown(&rt, "Use 0.5 to 16 GB."),
        "less memory than sbx takes"
    );
    click(&mut rt, "new-create");
    assert!(
        MADE.lock().unwrap().is_empty(),
        "Create waits for sizes sbx would take"
    );

    rt.update(|s, _| {
        let draft = s.draft_mut().unwrap();
        draft.cpus = rune::TextEdit::new("4");
        draft.memory = rune::TextEdit::new("6");
    });
    settle(&mut rt);
    assert_eq!(
        text_of(&rt, "new-command/content/value").as_deref(),
        Some("sbx create --name codex-site --cpus 4 --memory 6g codex /Users/dev/code/site")
    );
    click(&mut rt, "new-create");
    wait_until(&mut rt, |s| !s.draft().is_some_and(|d| d.creating));
    let made = MADE.lock().unwrap();
    assert_eq!(
        (made.len(), made[0].cpus, made[0].memory_mib),
        (1, Some(4), Some(6144))
    );
}

#[test]
fn env_files_show_their_names_never_their_values_and_go_to_sbx_by_path() {
    static MADE: Mutex<Vec<Request>> = Mutex::new(Vec::new());
    fn create(_: &Path, request: &Request) -> Result<(), String> {
        MADE.lock().unwrap().push(request.clone());
        Ok(())
    }
    let dir = std::env::temp_dir().join(format!("pail test {}-env-files", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let (env, bad) = (dir.join(".env"), dir.join("bad.env"));
    std::fs::write(
        &env,
        "# for the site\nAPI_URL=http://localhost\nTOKEN=sk-secret-1\n",
    )
    .unwrap();
    std::fs::write(&bad, "OK=1\nexport TOKEN=sk-secret-2\n").unwrap();

    // Env file `i` has been read, off the UI thread.
    let read = |s: &State, i: usize| {
        s.draft()
            .unwrap()
            .env_files
            .get(i)
            .is_some_and(|f| f.checked.is_some())
    };
    let mut rt = launch_with(
        (900.0, 1000.0),
        Backend {
            check: sample_ready,
            create,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_new_sandbox(&mut rt);
    choose_in(&mut rt, Some(dir.to_str().unwrap()));
    click(&mut rt, "new-more/trigger");

    click(&mut rt, "new-add-env-file");
    let (kind, options) = rt.file_dialog().expect("the file picker is open");
    assert_eq!(kind, rune::FileDialogKind::Open);
    assert_eq!(
        options.directory.as_deref(),
        Some(dir.as_path()),
        "in the workspace"
    );
    rt.resolve_file_dialog(Some(env.clone())).unwrap();
    wait_until(&mut rt, |s| read(s, 0));
    assert_eq!(
        text_of(&rt, "new-env-0/new-env-sets").as_deref(),
        Some("Sets API_URL and TOKEN.")
    );

    click(&mut rt, "new-add-env-file");
    rt.resolve_file_dialog(Some(bad.clone())).unwrap();
    wait_until(&mut rt, |s| read(s, 1));
    assert_eq!(
        text_of(&rt, "new-env-1/new-env-problem").as_deref(),
        Some("Line 2 has a space in its name. Each line is NAME=value, without export.")
    );
    let shown: Vec<String> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(
        !shown.iter().any(|t| t.contains("sk-secret")),
        "no value is ever on screen"
    );
    click(&mut rt, "new-create");
    wait_until(&mut rt, |s| !s.draft().unwrap().creating);
    assert!(
        MADE.lock().unwrap().is_empty(),
        "not with a file sbx would refuse"
    );

    click(&mut rt, "new-env-remove-1");
    let name = rt.state.draft().unwrap().name.text.clone();
    assert_eq!(
        text_of(&rt, "new-command/content/value"),
        Some(format!(
            "sbx create --name {name} --env-file {} codex {}",
            pail_core::cli::shell::quoted(env.to_str().unwrap()),
            pail_core::cli::shell::quoted(dir.to_str().unwrap())
        ))
    );

    // Read again at Create, as sbx is about to: a file broken since is caught, and shown, with
    // More options closed.
    click(&mut rt, "new-more/trigger");
    assert!(rt.find("new-env-files").is_none());
    std::fs::write(&env, "=sk-secret-3\n").unwrap();
    click(&mut rt, "new-create");
    wait_until(&mut rt, |s| !s.draft().unwrap().creating);
    assert!(MADE.lock().unwrap().is_empty());
    assert!(rt.state.draft().unwrap().more, "More options opens for it");
    assert_eq!(
        text_of(&rt, "new-env-0/new-env-problem").as_deref(),
        Some("Line 1 has no name before its =.")
    );
    // Fixed in an editor; coming back to Pail reads it again.
    std::fs::write(&env, "API_URL=http://localhost\n").unwrap();
    focus_window(&mut rt);
    wait_until(&mut rt, |s| {
        s.draft().unwrap().env_files[0]
            .checked
            .as_ref()
            .is_some_and(|c| c.is_ok())
    });
    assert_eq!(
        text_of(&rt, "new-env-0/new-env-sets").as_deref(),
        Some("Sets API_URL.")
    );
    click(&mut rt, "new-create");
    wait_until(&mut rt, |s| !s.draft().is_some_and(|d| d.creating));
    assert_eq!(MADE.lock().unwrap()[0].env_files, [env]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// An env file slow to read, on a network volume say, is read off the UI thread: the form says
/// Reading… meanwhile, and Create waits for it without holding up the window.
#[test]
fn a_slow_env_file_is_read_without_holding_up_the_window() {
    static HOLD: Mutex<()> = Mutex::new(());
    static MADE: AtomicUsize = AtomicUsize::new(0);
    fn env_file(_: &Path) -> Result<env_file::Summary, String> {
        drop(HOLD.lock());
        Ok(env_file::Summary {
            names: vec!["API_URL".into()],
            bare: 0,
        })
    }
    fn create(_: &Path, _: &Request) -> Result<(), String> {
        MADE.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
    let mut rt = launch_with(
        (900.0, 1000.0),
        Backend {
            check: sample_ready,
            env_file,
            create,
            ..offline()
        },
    );
    wait_until(&mut rt, loaded);
    open_new_sandbox(&mut rt);
    choose_in(&mut rt, Some("/Users/dev/code/site"));
    click(&mut rt, "new-more/trigger");

    let hold = HOLD.lock().unwrap();
    click(&mut rt, "new-add-env-file");
    rt.resolve_file_dialog(Some("/Volumes/share/.env".into()))
        .unwrap();
    settle(&mut rt);
    assert_eq!(
        text_of(&rt, "new-env-0/new-env-sets").as_deref(),
        Some("Reading…")
    );
    click(&mut rt, "new-create");
    settle(&mut rt);
    assert!(rt.state.draft().unwrap().creating);
    assert_eq!(MADE.load(Ordering::SeqCst), 0, "not before it's read");

    drop(hold);
    wait_until(&mut rt, |s| s.draft().is_none());
    assert_eq!(MADE.load(Ordering::SeqCst), 1);
}

#[test]
fn account_setup_returns_to_the_same_draft_and_preview() {
    let mut rt = runtime((900.0, 800.0));
    wait_until(&mut rt, |s| account(s, Service::OpenAi) == Account::Missing);
    open_new_sandbox(&mut rt);
    rt.paste("harbor-test");
    settle(&mut rt);
    choose_in(&mut rt, Some("/Users/dev/code/site"));
    click(&mut rt, "new-command/trigger");
    assert!(rt.state.draft().unwrap().command_hidden);
    click(&mut rt, "new-accounts");
    assert_eq!(text_of(&rt, "settings-crumb").as_deref(), Some("Accounts"));
    click(&mut rt, "settings-done");
    let draft = rt.state.draft().unwrap();
    assert_eq!(draft.name.text, "harbor-test");
    assert!(draft.command_hidden);
    click(&mut rt, "new-command/trigger");
    assert_eq!(
        text_of(&rt, "new-command/content/value").as_deref(),
        Some("sbx create --name harbor-test codex /Users/dev/code/site")
    );
}
