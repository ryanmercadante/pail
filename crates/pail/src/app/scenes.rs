//! Starting states for headless snapshots: `cargo run -- --snap out.png --scene ready`.

use super::*;

/// A scene: its name, and what it does to a fresh state.
type Scene = (&'static str, fn(&mut State));

pub(super) const SCENES: &[Scene] = &[
    ("harbor", |s| harbor_scene(s, Scheme::Light)),
    ("harbor-dark", |s| harbor_scene(s, Scheme::Dark)),
    ("remote", |s| remote_scene(s, Scheme::Light)),
    ("remote-dark", |s| remote_scene(s, Scheme::Dark)),
    ("remote-offline", |s| {
        remote_scene(s, Scheme::Light);
        let error = pail_core::cli::ssh::Error::Offline;
        s.remote.error = Some(error);
        s.remote.snapshot.error = Some(error.message().into());
    }),
    ("remote-setup", |s| {
        harbor_scene(s, Scheme::Light);
        s.remote.reset_form();
        s.modal = Modal::Settings(None);
        s.settings_page = Page::Remote;
    }),
    ("remote-settings", |s| {
        remote_scene(s, Scheme::Light);
        s.modal = Modal::Settings(None);
        s.settings_page = Page::Remote;
    }),
    ("remote-helper", |s| {
        remote_issue(s, pail_core::cli::ssh::Error::Helper)
    }),
    ("remote-command", |s| {
        remote_issue(s, pail_core::cli::ssh::Error::Command)
    }),
    ("destination-remote", |s| {
        remote_scene(s, Scheme::Light);
        new_form(s).destination = Some(Source::Remote);
    }),
    ("combined", |s| combined(s, Scheme::Light)),
    ("combined-dark", |s| combined(s, Scheme::Dark)),
    ("cloud-detail", |s| {
        combined(s, Scheme::Dark);
        s.selected = Some(Selection::Cloud("sbx_8c7f63a2".into()));
    }),
    ("cloud-offline", |s| {
        combined(s, Scheme::Light);
        s.selected = Some(Selection::Cloud("sbx_8c7f63a2".into()));
        s.cloud.snapshot.error = Some("Docker Cloud is unavailable.".into());
    }),
    ("cloud-access", |s| {
        combined(s, Scheme::Light);
        s.cloud.snapshot = pail_core::source::Snapshot::default();
        s.cloud.snapshot.error = Some("Cloud access requires a Docker Agentic Platform subscription. Run sbx login with a subscribed account.".into());
    }),
    ("cloud-empty", |s| {
        combined(s, Scheme::Light);
        s.cloud.snapshot.sandboxes.clear();
        s.filters.source = Some(Source::Cloud);
        s.selected = None;
    }),
    ("status-filter", |s| {
        combined(s, Scheme::Light);
        s.filters.status = Some("Running");
        s.filters.menu = Some(FilterMenu::Status);
    }),
    ("source-filter", |s| {
        combined(s, Scheme::Light);
        s.filters.menu = Some(FilterMenu::Source);
    }),
    ("destination", |s| {
        combined(s, Scheme::Light);
        let draft = new_form(s);
        draft.choose("/Users/dev/code/landing-page".into());
        draft.destination = Some(Source::Mac);
    }),
    ("destination-cloud", |s| {
        combined(s, Scheme::Dark);
        new_form(s).destination = Some(Source::Cloud);
    }),
    ("ready", |s| sample_scene(s, None)),
    ("no-selection", |s| {
        sample_scene(s, None);
        s.selected = None
    }),
    ("no-workspace", |s| sample_scene(s, Some("shell-scratch"))),
    ("two-workspaces", |s| {
        sample_scene(s, Some("claude-api-server"))
    }),
    ("new-sandbox", |s| {
        sample_scene(s, None);
        new_form(s);
    }),
    ("new-sandbox-filled", |s| {
        sample_scene(s, None);
        new_form(s).choose("/Users/dev/code/My Website".into())
    }),
    ("new-sandbox-more", |s| {
        sample_scene(s, None);
        let draft = new_form(s);
        draft.choose("/Users/dev/code/My Website".into());
        draft.more = true
    }),
    ("new-sandbox-folders", |s| {
        sample_scene(s, None);
        let draft = new_form(s);
        draft.choose("/Users/dev/code/My Website".into());
        draft.more = true;
        draft.add_folder("/Users/dev/code/shared-protos".into());
        draft.add_folder("/Users/dev/Documents/design notes".into());
        draft.folders[1].read_only = false;
        draft.add_folder("/Users/dev/code/a:b".into());
    }),
    ("new-sandbox-clone", |s| {
        sample_scene(s, None);
        let draft = new_form(s);
        draft.choose("/Users/dev/code/My Website".into());
        draft.more = true;
        draft.repo = true;
        draft.clone = true;
    }),
    ("new-sandbox-size", |s| {
        sample_scene(s, None);
        let draft = new_form(s);
        draft.choose("/Users/dev/code/My Website".into());
        draft.more = true;
        draft.cpus = TextEdit::new("4");
        draft.memory = TextEdit::new("64");
    }),
    ("new-sandbox-claude", |s| {
        sample_scene(s, None);
        s.accounts = Accounts::Known(sbx::Accounts::from([(Service::OpenAi, "oauth".into())]));
        let draft = new_form(s);
        draft.choose("/Users/dev/code/My Website".into());
        draft.pick_agent(pail_core::agent::Agent::Claude);
    }),
    ("settings-anthropic-key", |s| {
        sample_scene(s, None);
        s.modal = Modal::Settings(None);
        s.settings_page = Page::Accounts;
        s.accounts = Accounts::Known(sbx::Accounts::from([(Service::OpenAi, "oauth".into())]));
        s.key_entry = Some((Service::Anthropic, TextEdit::new("sk-ant-not-a-real-key")));
    }),
    ("new-sandbox-taken", |s| {
        sample_scene(s, None);
        new_form(s).choose("/Users/dev/code/pail".into())
    }),
    ("new-sandbox-creating", |s| {
        sample_scene(s, None);
        let draft = new_form(s);
        draft.choose("/Users/dev/code/My Website".into());
        draft.creating = true
    }),
    ("new-sandbox-failed", |s| {
        sample_scene(s, None);
        let draft = new_form(s);
        draft.choose("/Users/dev/code/My Website".into());
        draft.error = Some("error: sandbox 'codex-my-website' already exists; connect to the existing sandbox\n  try: sbx run --name codex-my-website".into());
    }),
    ("settings", |s| {
        sample_scene(s, None);
        s.rex = Some(Rex {
            app: "/Applications/Rex.app".into(),
            cli: "/Applications/Rex.app/rex".into(),
        });
        s.open_in = OpenIn::Rex;
        s.modal = Modal::Settings(None);
        s.accounts = Accounts::Known(sbx::Accounts::new());
    }),
    ("settings-key", |s| {
        sample_scene(s, None);
        s.modal = Modal::Settings(None);
        s.settings_page = Page::Accounts;
        s.accounts = Accounts::Known(sbx::Accounts::new());
        s.key_entry = Some((Service::OpenAi, TextEdit::new("sk-proj-not-a-real-key")));
    }),
    ("settings-accounts-failed", |s| {
        sample_scene(s, None);
        s.modal = Modal::Settings(None);
        s.settings_page = Page::Accounts;
        s.accounts = Accounts::Failed("sbx secret ls didn't finish within 15 seconds.".into());
    }),
    ("settings-appearance", |s| {
        sample_scene(s, None);
        s.modal = Modal::Settings(None);
        s.settings_page = Page::Appearance;
    }),
    ("settings-appearance-dark", |s| {
        sample_scene(s, None);
        s.modal = Modal::Settings(None);
        s.settings_page = Page::Appearance;
        s.scheme = Scheme::Dark;
    }),
    ("settings-cloud", |s| {
        sample_scene(s, None);
        s.modal = Modal::Settings(None);
        s.settings_page = Page::Cloud;
        s.cloud.enabled = true;
        let rows = [
            ("build", "codex", "running"),
            ("docs-preview", "claude", "stopped"),
        ]
        .into_iter()
        .map(|(name, agent, status)| Sandbox {
            id: format!("sbx_{name}"),
            name: name.into(),
            agent: agent.into(),
            status: status.into(),
            ..Sandbox::default()
        })
        .collect();
        s.cloud
            .snapshot
            .record(Ok(rows), std::time::SystemTime::now());
    }),
    ("settings-shortcuts", |s| {
        sample_scene(s, None);
        s.modal = Modal::Settings(None);
        s.settings_page = Page::Shortcuts;
    }),
    ("settings-accounts", |s| {
        sample_scene(s, None);
        s.modal = Modal::Settings(None);
        s.settings_page = Page::Accounts;
        s.accounts = Accounts::Known(sbx::Accounts::new());
    }),
    ("settings-signed-in", |s| {
        sample_scene(s, None);
        s.modal = Modal::Settings(None);
        s.settings_page = Page::Accounts;
        s.accounts = Accounts::Known(sbx::Accounts::from([(Service::OpenAi, "oauth".into())]));
    }),
    ("stopping", |s| {
        sample_scene(s, None);
        s.stopping.insert(sandbox::samples()[0].name.clone());
    }),
    ("stop-failed", |s| {
        sample_scene(s, None);
        s.stop_failed = Some((
            sandbox::samples()[0].name.clone(),
            "error: sandboxd is not running\n  try: sbx daemon start".into(),
        ));
    }),
    ("remove", |s| {
        sample_scene(s, Some("codex-pail"));
        s.modal = Modal::Remove(remove::Removal::new(&sandbox::samples()[1]));
    }),
    ("remove-typed", |s| {
        sample_scene(s, Some("codex-pail"));
        let mut removal = remove::Removal::new(&sandbox::samples()[1]);
        removal.typed = TextEdit::new("codex-pail");
        s.modal = Modal::Remove(removal);
    }),
    ("remove-failed", |s| {
        sample_scene(s, Some("codex-pail"));
        let mut removal = remove::Removal::new(&sandbox::samples()[1]);
        removal.typed = TextEdit::new("codex-pail");
        removal.error = Some("error: sandboxd is not running\n  try: sbx daemon start".into());
        s.modal = Modal::Remove(removal);
    }),
    ("new-sandbox-signed-out", |s| {
        sample_scene(s, None);
        s.accounts = Accounts::Known(sbx::Accounts::new());
        new_form(s).choose("/Users/dev/code/site".into())
    }),
    ("cli-missing", |s| s.cli = Cli::Missing),
    ("cli-failed", |s| {
        s.cli = Cli::Failed {
            message: "error: sandboxd is not running\nRun `sbx daemon start` and try again.".into(),
        }
    }),
    ("list-loading", |s| s.cli = sample_ready()),
    ("list-empty", |s| {
        s.cli = sample_ready();
        s.inventory = Inventory::Loaded(Vec::new())
    }),
    ("refresh-failed", |s| {
        sample_scene(s, None);
        s.refresh_failed = Some("error: sandboxd is not running".into())
    }),
    ("list-failed", |s| {
        s.cli = sample_ready();
        s.inventory = Inventory::Failed("sbx ls didn't finish within 15 seconds.".into())
    }),
    ("signed-out", |s| {
        s.cli = sample_ready();
        s.inventory = Inventory::Failed("error: not signed in to Docker\n  try: sbx login".into())
    }),
    ("daemon-failed", |s| {
        s.cli = sample_ready();
        s.inventory = Inventory::Failed(
            "error: start daemon: the startup deadline passed before the daemon could be started"
                .into(),
        )
    }),
    ("workspace-missing", |s| {
        sample_scene(s, Some("codex-pail"));
        missing_workspace(s, "codex-pail")
    }),
    ("new-sandbox-env", |s| {
        sample_scene(s, None);
        // Read as they'd be, not from this Mac, here and when the window comes to the front.
        s.backend.env_file = |path| match path.file_name().and_then(|n| n.to_str()) {
            Some(".env") => Ok(env_file::Summary {
                names: [
                    "API_URL",
                    "DATABASE_URL",
                    "STRIPE_KEY",
                    "DEBUG",
                    "PORT",
                    "NODE_ENV",
                ]
                .map(String::from)
                .to_vec(),
                bare: 0,
            }),
            _ => Err(
                "Line 3 has a space in its name. Each line is NAME=value, without export.".into(),
            ),
        };
        let read = s.backend.env_file;
        let draft = new_form(s);
        draft.choose("/Users/dev/code/My Website".into());
        draft.more = true;
        for file in [
            "/Users/dev/code/My Website/.env",
            "/Users/dev/code/My Website/old.env",
        ] {
            draft.add_env_file(file.into());
        }
        let found: Vec<_> = draft
            .env_paths()
            .into_iter()
            .map(|path| {
                let checked = read(&path);
                (path, checked)
            })
            .collect();
        draft.env_files_read(&found);
    }),
    ("new-sandbox-shell", |s| {
        sample_scene(s, None);
        let draft = new_form(s);
        draft.choose("/Users/dev/code/My Website".into());
        draft.pick_agent(Agent::Shell);
    }),
    ("ports-stopped", |s| sample_scene(s, Some("codex-pail"))),
    ("ports-publishing", |s| {
        sample_scene(s, None);
        s.modal = Modal::Publish;
        s.port_entry = TextEdit::new("8080:3000");
        s.port_busy = s.local_name().map(str::to_owned);
    }),
    ("ports-wrong", |s| {
        sample_scene(s, None);
        s.modal = Modal::Publish;
        s.port_entry = TextEdit::new("web");
    }),
    ("ports-failed", |s| {
        sample_scene(s, None);
        s.modal = Modal::Publish;
        s.port_entry = TextEdit::new("3000");
        s.port_error = s
            .local_name()
            .map(str::to_owned)
            .map(|name| (name, "error: host port 3000 is already in use".into()));
    }),
    ("blocked-allow", |s| {
        sample_scene(s, None);
        let name = s.local_name().map(str::to_owned).unwrap_or_default();
        let mut blocked = policy::sample_log(jiff::Timestamp::now()).blocked(None);
        blocked[0].standing = policy::Standing::Refused;
        blocked[2].standing = policy::Standing::Allowed;
        s.modal = Modal::Allow(blocked[0].target.clone(), policy::Scope::Sandbox);
        s.blocked.set(&name, Ok(blocked));
    }),
    ("workspace-missing-running", |s| {
        sample_scene(s, None);
        missing_workspace(s, sandbox::samples()[0].name.clone().as_str())
    }),
];

/// The Mac snapshots and tests pretend to run on.
pub(super) const SAMPLE_HOST: Host = Host {
    cpus: 8,
    memory_mib: 16 * 1024,
};

/// A CLI that answered, for snapshots and tests.
pub(super) fn sample_ready() -> Cli {
    Cli::Ready {
        path: "/opt/homebrew/bin/sbx".into(),
        version: "v0.55.0".into(),
    }
}

/// The samples listed, with `selected` (or the first) selected.
pub(super) fn sample_scene(s: &mut State, selected: Option<&str>) {
    s.cloud = cloud::Cloud::default();
    s.remote = remote::Remote::default();
    s.cli = sample_ready();
    s.host = SAMPLE_HOST;
    listed(s, (s.listings.current(), Ok(sandbox::samples())));
    if let Some(name) = selected {
        s.selected = Some(Selection::Local(name.into()))
    }
    if let Some(name) = s.local_name().map(str::to_owned) {
        s.ports.set(&name, Ok(sandbox::sample_ports(&name)));
        let log = policy::sample_log(jiff::Timestamp::now());
        s.blocked.set(&name, Ok(log.blocked(None)));
    }
}

/// `name`'s workspace folder moved away.
pub(super) fn missing_workspace(s: &mut State, name: &str) {
    let list = sandbox::samples()
        .into_iter()
        .map(|sb| Sandbox {
            workspace_missing: sb.name == name,
            ..sb
        })
        .collect();
    let attempt = s.listings.next();
    listed(s, (attempt, Ok(list)));
}

/// Opens an empty New Sandbox form and returns it.
fn new_form(s: &mut State) -> &mut Draft {
    s.modal = Modal::NewSandbox(Draft::new(s.host));
    s.draft_mut().expect("just opened")
}

/// A typical suggested name and a short path, alongside the long-name stress case in `ready`.
fn harbor_scene(s: &mut State, scheme: Scheme) {
    sample_scene(s, None);
    s.scheme = scheme;
    if let Inventory::Loaded(rows) = &mut s.inventory {
        let sb = &mut rows[0];
        sb.name = "codex-still-web".into();
        sb.workspaces = vec!["/Users/dev/code/still-web".into()];
        s.selected = Some(Selection::Local(sb.name.clone()));
        s.ports.set(
            &sb.name,
            Ok(sandbox::sample_ports(&sandbox::samples()[0].name)),
        );
        let mut blocked = policy::sample_log(jiff::Timestamp::now()).blocked(None);
        blocked.truncate(2);
        s.blocked.set(&sb.name, Ok(blocked));
    }
}

/// Synthetic inventory for inspecting the combined layout without a subscription.
fn combined(s: &mut State, scheme: Scheme) {
    harbor_scene(s, scheme);
    if let Inventory::Loaded(rows) = &mut s.inventory {
        rows.truncate(4);
        rows[2].status = "running".into();
        rows[3].name = "docs".into();
        rows[3].agent = "shell".into();
        rows[3].status = "stopped".into();
    }
    s.cloud.enabled = true;
    let rows = [
        ("sbx_8c7f63a2", "still-web", "codex", "running"),
        ("sbx_61d9bf84", "design-system", "claude", "running"),
        ("sbx_20b7c045", "build-runner", "codex", "stopped"),
    ]
    .into_iter()
    .map(|(id, name, agent, status)| Sandbox {
        id: id.into(),
        name: name.into(),
        agent: agent.into(),
        status: status.into(),
        created_at: "2026-12-14T10:21:00Z".into(),
        ..Sandbox::default()
    })
    .collect();
    s.cloud
        .snapshot
        .record(Ok(rows), std::time::SystemTime::now());
}

fn remote_issue(s: &mut State, error: pail_core::cli::ssh::Error) {
    remote_scene(s, Scheme::Dark);
    s.remote.error = Some(error);
    s.remote.snapshot = pail_core::source::Snapshot::default();
    s.remote.snapshot.error = Some(error.message().into());
    s.selected = None;
    s.modal = Modal::Settings(None);
    s.settings_page = Page::Remote;
}

fn remote_scene(s: &mut State, scheme: Scheme) {
    combined(s, scheme);
    if let Inventory::Loaded(rows) = &mut s.inventory {
        rows.truncate(2);
    }
    s.cloud.snapshot.sandboxes.truncate(2);
    s.remote.config = Some(remote::Config {
        name: "Dev server".into(),
        alias: "dev-server".into(),
    });
    s.remote.reset_form();
    let rows = [
        ("sbx_a381df21", "still-web", "codex", "running"),
        ("sbx_b834ae12", "pail", "claude", "running"),
        ("sbx_cd3ef112", "worker", "shell", "stopped"),
    ]
    .into_iter()
    .map(|(id, name, agent, status)| Sandbox {
        id: id.into(),
        name: name.into(),
        agent: agent.into(),
        status: status.into(),
        created_at: "2026-12-14T16:25:00Z".into(),
        workspaces: vec![format!("/home/dev/code/{name}")],
        ..Default::default()
    })
    .collect();
    s.remote
        .snapshot
        .record(Ok(rows), std::time::SystemTime::now());
    s.selected = Some(Selection::Remote("sbx_a381df21".into()));
}
