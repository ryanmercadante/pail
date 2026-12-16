//! The New Sandbox dialog: a name, a folder picked in the native folder picker (which suggests a
//! name when none was typed), the agent (Codex, Claude Code or a shell), and a closed More options
//! section with clone mode, extra folders, env files, CPUs and memory, with the `sbx create`
//! command Create runs.

use std::path::{Path, PathBuf};

use rune::{El, Key, KeyEvent, Mods, ScrollSpec, TextEdit, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, Callout, Collapsible, Dialog, Field, IconButton, IconButtonVariant, Kit,
    Loader, SegmentedControl, Switch, TextInput, glyphs,
};

use super::{harbor, inventory::Source};
use crate::ui::accounts::{Account, Accounts};
use pail_core::agent::{Agent, Service};
use pail_core::cli::host::Host;
use pail_core::cli::shell::quoted;
use pail_core::env_file::Summary;
use pail_core::sandbox::{Folder, Request, Sandbox};

/// The form's contents. The app keeps one while the form is up.
#[derive(Default)]
pub struct Draft {
    /// None when This Mac is the only configured destination.
    pub destination: Option<Source>,
    pub name: TextEdit,
    pub folder: Option<PathBuf>,
    /// Codex to begin with.
    pub agent: Agent,
    /// The name last suggested for a folder, so picking another can tell whether it was edited.
    suggested: String,
    /// More options is open. It starts closed, and closing it keeps what's in it.
    pub more: bool,
    pub command_hidden: bool,
    /// The folder is the top of a Git repository, so clone mode can be offered.
    pub repo: bool,
    /// Clone mode was asked for. It only counts while the folder is a repository.
    pub clone: bool,
    /// Extra folders, in the order they were added.
    pub folders: Vec<Folder>,
    /// Env files, in the order they were added, which is the order sbx reads them in.
    pub env_files: Vec<EnvFile>,
    /// CPUs, as typed. Empty leaves it to sbx.
    pub cpus: TextEdit,
    /// Memory in GiB (GB, as macOS writes it), as typed. Empty leaves it to sbx.
    pub memory: TextEdit,
    /// This Mac's CPUs and memory, the most a sandbox can have.
    pub host: Host,
    /// `sbx create` is running. The form stays up, unchangeable, until it answers.
    pub creating: bool,
    /// Why the last Create failed, shown until the next one.
    pub error: Option<String>,
}

impl Draft {
    /// An empty form, for a sandbox on `host`.
    pub fn new(host: Host) -> Draft {
        Draft {
            host,
            ..Draft::default()
        }
    }

    /// Sets the folder. The name follows it while it's empty or still the last suggestion, so a
    /// name typed first is kept.
    pub fn choose(&mut self, folder: PathBuf) {
        self.folder = Some(folder);
        self.suggest();
    }

    /// Sets the agent. A suggested name follows it, as it follows the folder.
    pub fn pick_agent(&mut self, agent: Agent) {
        self.agent = agent;
        if self.folder.is_some() {
            self.suggest();
        }
    }

    /// Suggests a name for the agent and folder, in place of the name while it's empty or still
    /// the last suggestion.
    fn suggest(&mut self) {
        let Some(folder) = &self.folder else {
            return;
        };
        let suggested = suggested_name(self.agent, folder);
        if self.name.text.trim().is_empty() || self.name.text == self.suggested {
            self.name = TextEdit::new(suggested.clone());
        }
        self.suggested = suggested;
    }

    /// Adds an extra folder, read-only to begin with, so the agent can't change it unless asked to.
    pub fn add_folder(&mut self, path: PathBuf) {
        self.folders.push(Folder {
            path,
            read_only: true,
        });
    }

    /// Why extra folder `i` can't be passed to sbx, or `None` when it can.
    pub fn folder_problem(&self, i: usize) -> Option<String> {
        let path = &self.folders[i].path;
        if path.as_os_str().as_encoded_bytes().contains(&b':') {
            // sbx v0.56.0 splits a path at `:/`, as a path inside the sandbox, and at a trailing
            // `:ro`: it mounts `/a:/b` as `/a` at `/b`. Other colons get through, but refusing
            // every colon is a rule people can follow.
            Some("sbx can't take a folder with a colon in its path.".into())
        } else if self.folder.as_ref() == Some(path) {
            Some("This is the sandbox's own folder.".into())
        } else if self.folders[..i].iter().any(|f| f.path == *path) {
            Some("This folder is already added.".into())
        } else {
            None
        }
    }

    /// Adds an env file, to be read.
    pub fn add_env_file(&mut self, path: PathBuf) {
        self.env_files.push(EnvFile {
            path,
            checked: None,
        });
    }

    /// The env files' paths, to read.
    pub fn env_paths(&self) -> Vec<PathBuf> {
        self.env_files.iter().map(|f| f.path.clone()).collect()
    }

    /// Shows what reading found, for each file still added.
    pub fn env_files_read(&mut self, read: &[(PathBuf, Result<Summary, String>)]) {
        for file in &mut self.env_files {
            if let Some((_, checked)) = read.iter().find(|(path, _)| *path == file.path) {
                file.checked = Some(checked.clone());
            }
        }
    }

    /// Why env file `i` can't be passed to sbx, or `None` when it can.
    pub fn env_file_problem(&self, i: usize) -> Option<String> {
        let file = &self.env_files[i];
        match &file.checked {
            Some(Err(problem)) => Some(problem.clone()),
            _ if self.env_files[..i].iter().any(|f| f.path == file.path) => {
                Some("This file is already added.".into())
            }
            _ => None,
        }
    }

    /// Clone mode is asked for and the folder is a repository.
    pub fn cloning(&self) -> bool {
        self.clone && self.repo
    }

    /// What to create, when the form is complete, valid and not already creating. Env files are
    /// read and checked by Create itself, rather than the button waiting on them, since a file is
    /// fixed outside Pail.
    pub fn to_create(&self, taken: &[Sandbox]) -> Option<Request> {
        let name = self.name.text.trim();
        let ready = matches!(self.destination, None | Some(Source::Mac))
            && !self.creating
            && name_problem(name, taken).is_none()
            && (0..self.folders.len()).all(|i| self.folder_problem(i).is_none())
            && cpus(&self.cpus.text, self.host).is_ok()
            && memory(&self.memory.text, self.host).is_ok();
        self.preview().filter(|_| ready)
    }

    /// The request as typed so far, valid or not, for the command preview: once there's a name
    /// and a folder.
    fn preview(&self) -> Option<Request> {
        let name = self.name.text.trim();
        self.folder
            .clone()
            .filter(|_| !name.is_empty())
            .map(|workspace| Request {
                name: name.to_owned(),
                agent: self.agent.id().to_owned(),
                workspace,
                folders: self.folders.clone(),
                clone: self.cloning(),
                // As far as they're valid; Create waits until both are.
                cpus: cpus(&self.cpus.text, self.host).unwrap_or(None),
                memory_mib: memory(&self.memory.text, self.host).unwrap_or(None),
                env_files: self.env_files.iter().map(|f| f.path.clone()).collect(),
            })
    }
}

/// An env file for the new sandbox, and what Pail found in it when it was last read: what it
/// sets, or why sbx would refuse it. `None` until it's first read, which is off the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub struct EnvFile {
    pub path: PathBuf,
    pub checked: Option<Result<Summary, String>>,
}

/// What reading env files found, by path.
pub type EnvFilesRead = Vec<(PathBuf, Result<Summary, String>)>;

/// `<agent>-<folder>`, as `sbx` names a sandbox by default, with the folder lowercased and each run
/// of anything but ASCII letters and digits turned into one hyphen, so it's always a valid name.
pub fn suggested_name(agent: Agent, folder: &Path) -> String {
    let base = folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut name = format!("{}-", agent.id());
    for c in base.chars() {
        if c.is_ascii_alphanumeric() {
            name.push(c.to_ascii_lowercase());
        } else if !name.ends_with('-') {
            name.push('-');
        }
    }
    let name = name.trim_end_matches('-');
    name[..name.len().min(63)].trim_end_matches('-').to_owned()
}

/// Why `sbx create --name` would refuse `name`, or `None` when it's fine. `sbx` allows 2–63 ASCII
/// letters, digits, hyphens or periods, each period-separated part starting and ending with a
/// letter or digit, and reserves `default`. A name already listed is refused here too.
pub fn name_problem(name: &str, taken: &[Sandbox]) -> Option<String> {
    let alnum = |c: char| c.is_ascii_alphanumeric();
    if name.is_empty() {
        Some("Enter a name.".into())
    } else if !name.chars().all(|c| alnum(c) || c == '-' || c == '.') {
        Some("Use only letters, numbers, hyphens and periods.".into())
    } else if !(2..=63).contains(&name.len()) {
        Some("Use 2 to 63 characters.".into())
    } else if name
        .split('.')
        .any(|part| !part.starts_with(alnum) || !part.ends_with(alnum))
    {
        Some("Start and end with a letter or number, and around each period.".into())
    } else if name.eq_ignore_ascii_case("default") {
        Some("\"default\" is reserved.".into())
    } else if taken.iter().any(|s| s.name == name) {
        Some(format!("A sandbox named {name} already exists."))
    } else {
        None
    }
}

/// The CPUs typed: `None` when empty, which leaves it to sbx, or why sbx would refuse them. A
/// sandbox can have from one CPU to all of the Mac's.
pub fn cpus(typed: &str, host: Host) -> Result<Option<u32>, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(None);
    }
    let most = if host.cpus == 0 { u32::MAX } else { host.cpus };
    match typed.parse::<u32>() {
        Ok(n) if (1..=most).contains(&n) => Ok(Some(n)),
        _ if host.cpus == 0 => Err("Use a whole number of CPUs.".into()),
        _ => Err(format!("Use 1 to {most}.")),
    }
}

/// The least memory sbx gives a sandbox.
const MIN_MEMORY_MIB: u64 = 512;

/// The memory typed, in GB, as MiB: `None` when empty, which leaves it to sbx, or why sbx would
/// refuse it. sbx takes at least 512 MiB and at most the Mac's memory.
pub fn memory(typed: &str, host: Host) -> Result<Option<u64>, String> {
    let typed = typed.trim();
    if typed.is_empty() {
        return Ok(None);
    }
    let most = if host.memory_mib == 0 {
        u64::MAX
    } else {
        host.memory_mib
    };
    let mib = typed
        .parse::<f64>()
        .ok()
        .filter(|gb| gb.is_finite() && *gb >= 0.0)
        .map(|gb| (gb * 1024.0).round() as u64);
    match mib {
        Some(mib) if (MIN_MEMORY_MIB..=most).contains(&mib) => Ok(Some(mib)),
        _ if host.memory_mib == 0 => Err("Use 0.5 GB or more.".into()),
        _ => Err(format!("Use 0.5 to {}.", gigabytes(most))),
    }
}

/// MiB in GB as macOS writes memory, which counts 1024 MiB to the GB: `16 GB`, `1.5 GB`.
fn gigabytes(mib: u64) -> String {
    let gb = mib as f64 / 1024.0;
    if mib.is_multiple_of(1024) {
        format!("{gb:.0} GB")
    } else {
        format!("{gb:.1} GB")
    }
}

/// The memory sbx gives a sandbox when it isn't asked for any: half the Mac's, from 512 MiB to
/// 32 GiB.
fn default_memory_mib(host: Host) -> u64 {
    (host.memory_mib / 2).clamp(MIN_MEMORY_MIB, 32 * 1024)
}

/// The command Create will run, quoted as it would be typed in Terminal. Pail itself passes each
/// argument separately, never through a shell.
pub fn command(request: &Request) -> String {
    let mut command = String::from("sbx create");
    for arg in request.args() {
        command.push(' ');
        command.push_str(&quoted(&arg.to_string_lossy()));
    }
    command
}

/// What the form does, in the app's state.
pub struct Actions<S> {
    /// Reaches the draft.
    pub access: fn(&mut S) -> Option<&mut Draft>,
    /// Closes the form, except while `sbx create` runs.
    pub cancel: fn(&mut S),
    /// Picks a folder.
    pub choose: fn(&mut S, &mut Tx),
    /// Picks an extra folder to add.
    pub accounts_for_draft: fn(&mut S),
    pub add_folder: fn(&mut S, &mut Tx),
    /// Picks an env file to add.
    pub add_env_file: fn(&mut S, &mut Tx),
    /// Runs `sbx create`.
    pub create: fn(&mut S, &mut Tx),
}

/// The form as a modal dialog on `layer`. Cancel, Esc and a click outside close it, except while
/// `sbx create` runs. `accounts` says whether the agent picked has an account to sign in with.
pub fn dialog<S: 'static>(
    draft: &Draft,
    taken: &[Sandbox],
    sources: &[(Source, &str)],
    accounts: &Accounts,
    k: &Kit,
    layer: &mut Vec<El>,
    actions: Actions<S>,
) {
    let Actions {
        access,
        cancel,
        choose,
        add_folder,
        accounts_for_draft,
        add_env_file,
        create,
    } = actions;
    let creating = draft.creating;
    let name = draft.name.text.trim();
    // An empty name isn't an error yet: it's where the form starts.
    let problem = if name.is_empty() {
        None
    } else {
        name_problem(name, taken)
    };
    let value = |t: String, ink| {
        text(t)
            .key("value")
            .font(k.ty.ui)
            .color(ink)
            .selectable(true)
            .wrap()
    };

    let folder_value = match &draft.folder {
        Some(folder) => value(folder.to_string_lossy().into_owned(), k.c.text_base),
        None => value("No folder chosen".into(), k.c.text_faint),
    };
    let folder_row = Field::new()
        .label("Workspace")
        .control(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .radius(9.0)
                .border(1.0, k.c.border_base)
                .padding(8.0)
                .child(rune::icon(&harbor::FOLDER, 19.0).color(k.c.text_accent))
                .child(folder_value.grow(1.0).min_w(0.0).shrink())
                .child(
                    Button::new(if draft.folder.is_some() {
                        "Change…"
                    } else {
                        "Choose…"
                    })
                    .disabled(creating)
                    .on_press_tx(choose)
                    .build(k)
                    .key("new-choose"),
                ),
        )
        .build(k)
        .key("new-folder");
    let name_field = Field::new()
        .label("Sandbox name")
        .error_opt(problem.clone())
        .control(
            TextInput::new(&draft.name)
                .label("Sandbox name")
                .placeholder("my-sandbox")
                .height(36.0)
                .width(None)
                .invalid(problem.is_some())
                .read_only(creating)
                .on_edit(move |s: &mut S| &mut access(s).expect("the dialog shows a draft").name)
                // Return creates, as the default button would.
                .on_submit(create)
                // The field would otherwise keep Esc to itself.
                .on_key(move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                    let esc = ev.key == Key::Escape && ev.mods == Mods::default();
                    if esc {
                        cancel(s)
                    }
                    esc
                })
                .build(k)
                .key("new-name"),
        )
        .build(k);
    let labels = Agent::ALL.map(Agent::label);
    let picker = SegmentedControl::new(&labels, Agent::ALL.iter().position(|a| *a == draft.agent))
        .label("Agent")
        .width(None)
        .icon(0, &harbor::CODE)
        .icon(1, &harbor::STAR)
        .icon(2, &harbor::PROMPT)
        .on_pick(move |s: &mut S, i: usize, _: &mut Tx| {
            if let Some(draft) = access(s).filter(|d| !d.creating) {
                draft.pick_agent(Agent::ALL[i])
            }
        })
        .build(k)
        .key("new-agent-picker");
    // Only once sbx has said there's no account, not while it can't say.
    let signed_out = draft
        .agent
        .service()
        .filter(|&service| accounts.get(service) == Account::Missing);
    let note = match (draft.agent, signed_out) {
        (Agent::Shell, _) => Some(
            text("No agent: Open gives you a bash shell in the workspace.")
                .key("new-shell-about")
                .color(k.c.text_faint),
        ),
        (_, Some(Service::OpenAi)) => Some(text("Codex will start signed out. Connect an OpenAI account in Settings.")
            .key("new-signed-out")
            .color(k.c.warning.fg)),
        // Claude Code can sign in on its own, so this is no warning.
        (_, Some(Service::Anthropic)) => Some(text("Claude Code will ask you to sign in with /login unless you save an Anthropic API key in Settings.")
            .key("new-signed-out")
            .color(k.c.text_faint)),
        (_, None) => None,
    }
    .map(|note| note.font(k.ty.small).wrap());
    let agent_value = col()
        .w_full()
        .gap(6.0)
        .child(row().w_full().child(picker))
        .children(note)
        .children(signed_out.map(|_| {
            row().child(
                Button::new("Set up in Accounts…")
                    .variant(ButtonVariant::Ghost)
                    .on_press(accounts_for_draft)
                    .disabled(creating)
                    .build(k)
                    .key("new-accounts"),
            )
        }));
    let agent = Field::new()
        .label("Agent")
        .control(agent_value)
        .build(k)
        .key("new-agent");
    // Once there's something to create.
    let more = Collapsible::new("More options", draft.more)
        .arrow_always()
        .disabled(creating)
        .on_toggle(move |s: &mut S| {
            if let Some(draft) = access(s) {
                draft.more = !draft.more
            }
        })
        .child(
            col()
                .w_full()
                .pt(8.0)
                .gap(16.0)
                .child(clone(draft, k, access))
                .child(size(draft, k, access, cancel, create))
                .child(folders(draft, k, access, add_folder))
                .child(env_files(draft, k, access, add_env_file)),
        )
        .build(k)
        .key("new-more");
    let preview = draft.preview().map(|request| {
        Collapsible::new("Command preview", !draft.command_hidden)
            .arrow_always()
            .disabled(creating)
            .on_toggle(move |s: &mut S| {
                if let Some(draft) = access(s) {
                    draft.command_hidden = !draft.command_hidden
                }
            })
            .child(
                col()
                    .w_full()
                    .padding(10.0)
                    .radius(6.0)
                    .fill(k.c.bg_deep)
                    .border(1.0, k.c.border_muted)
                    .child(
                        text(command(&request))
                            .key("value")
                            .font(k.ty.mono)
                            .color(k.c.text_base)
                            .selectable(true)
                            .wrap(),
                    ),
            )
            .build(k)
            .key("new-command")
    });
    let error = draft.error.as_ref().map(|message| {
        Callout::danger()
            .title("Couldn't create the sandbox")
            .description(message.clone())
            .role("alert")
            .build(k)
            .key("new-error")
    });
    let remote = !matches!(draft.destination, None | Some(Source::Mac));
    let destination = draft.destination.map(|choice| {
        let labels: Vec<_> = sources.iter().map(|(_, name)| *name).collect();
        let options: Vec<_> = sources.iter().map(|(src, _)| *src).collect();
        let mut picker =
            SegmentedControl::new(&labels, options.iter().position(|&src| src == choice))
                .label("Destination")
                .width(None);
        for (i, source) in options.iter().enumerate() {
            picker = picker.icon(
                i,
                match source {
                    Source::Mac => &harbor::MAC,
                    Source::Remote => &harbor::SERVER,
                    Source::Cloud => &harbor::CLOUD,
                },
            );
        }
        let picker = picker
            .on_pick(move |s: &mut S, i: usize, _: &mut Tx| {
                if let Some(d) = access(s).filter(|d| !d.creating) {
                    d.destination = Some(options[i]);
                }
            })
            .build(k)
            .key("new-destination");
        Field::new()
            .label("Destination")
            .control(row().w_full().child(picker))
            .build(k)
    });
    let fields = col()
        .key("new-sandbox")
        .w_full()
        .padding(20.0)
        .gap(16.0)
        .children(destination);
    let fields = if remote {
        fields.child(
            col()
                .w_full()
                .padding(14.0)
                .gap(6.0)
                .fill(k.c.layer_01)
                .radius(8.0)
                .child(
                    text(if draft.destination == Some(Source::Remote) {
                        "Remote sandboxes are read-only"
                    } else {
                        "Cloud creation is unavailable"
                    })
                    .key("new-read-only")
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base),
                )
                .child(
                    text("Choose This Mac to create a sandbox with a local workspace.")
                        .font(k.ty.ui)
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        )
    } else {
        fields
            .child(folder_row)
            .child(agent)
            .child(name_field)
            .child(more)
            .children(preview)
            .children(error)
    };
    // Scrolls once More options holds more than the window has room for.
    let body = col()
        .key("new-sandbox-scroll")
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(fields);

    let note = creating.then(|| {
        text("The first sandbox for an agent can take a minute while sbx downloads it.")
            .key("new-creating")
            .font(k.ty.small)
            .color(k.c.text_faint)
            .wrap()
            .grow(1.0)
    });
    let ready = draft.to_create(taken).is_some();
    let create_button = if creating {
        Button::new("Creating…")
            .variant(ButtonVariant::Loading)
            .leading(Loader::new().size(12.0).build(k))
    } else {
        Button::new(if draft.destination.is_some() {
            "Create on This Mac"
        } else {
            "Create"
        })
        .variant(ButtonVariant::Submit)
        .disabled(!ready)
        .on_press_tx(create)
    };
    let actions = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .justify_end()
        .children(note)
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .disabled(creating)
                .on_press(cancel)
                .build(k)
                .key("new-cancel"),
        )
        .child(if remote {
            Button::new("Use This Mac")
                .variant(ButtonVariant::Submit)
                .on_press_tx(move |s: &mut S, tx| {
                    if let Some(d) = access(s) {
                        d.destination = Some(Source::Mac);
                        tx.focus("new-name", false);
                    }
                })
                .build(k)
                .key("new-use-local")
        } else {
            create_button.build(k).key("new-create")
        });

    Dialog::new("new-sandbox-dialog", "New Sandbox")
        .open(true)
        .width(584.0)
        .fit()
        .close_disabled(creating)
        .on_close(cancel)
        .child(body)
        .footer(actions)
        .build(k, layer);
}

/// Clone mode, offered once the folder is a Git repository.
fn clone<S: 'static>(draft: &Draft, k: &Kit, access: fn(&mut S) -> Option<&mut Draft>) -> El {
    let name = draft.name.text.trim();
    let about = if draft.repo {
        let remote = if name.is_empty() {
            "sandbox-<name>".to_owned()
        } else {
            format!("sandbox-{name}")
        };
        format!(
            "The agent works on its own clone of the repository, inside the sandbox, and can't change your files. Bring its commits over with git fetch {remote}."
        )
    } else if draft.folder.is_some() {
        "For a folder that's a Git repository. This one isn't.".to_owned()
    } else {
        "For a folder that's a Git repository.".to_owned()
    };
    let toggle = Switch::new(draft.cloning())
        .label("Private Git clone")
        .hide_label()
        .disabled(draft.creating || !draft.repo)
        .on_toggle(move |s: &mut S| {
            if let Some(draft) = access(s).filter(|d| d.repo && !d.creating) {
                draft.clone = !draft.clone
            }
        })
        .build(k)
        .key("new-clone");
    col()
        .w_full()
        .gap(4.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text("Private Git clone")
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(rune::spacer())
                .child(toggle),
        )
        .child(
            text(about)
                .key("new-clone-about")
                .font(k.ty.small)
                .color(k.c.text_faint)
                .selectable(true)
                .wrap(),
        )
}

/// Extra folders: one row each, with whether the agent can change it and a Remove button, then
/// Add Folder…. Nothing changes while `sbx create` runs.
fn folders<S: 'static>(
    draft: &Draft,
    k: &Kit,
    access: fn(&mut S) -> Option<&mut Draft>,
    add_folder: fn(&mut S, &mut Tx),
) -> El {
    const MODES: [&str; 2] = ["Read-only", "Writable"];
    let creating = draft.creating;
    let rows = draft.folders.iter().enumerate().map(|(i, folder)| {
        let mode = SegmentedControl::new(&MODES, Some(usize::from(!folder.read_only)))
            .label("Access")
            .fit()
            .on_pick(move |s: &mut S, pick: usize, _: &mut Tx| {
                if !creating && let Some(f) = access(s).and_then(|d| d.folders.get_mut(i)) {
                    f.read_only = pick == 0
                }
            })
            .build(k)
            .key(format!("new-extra-mode-{i}"));
        let remove = IconButton::new(&glyphs::CLOSE)
            .variant(IconButtonVariant::Ghost)
            .label("Remove")
            .help("Remove this folder")
            .disabled(creating)
            .on_press(move |s: &mut S| {
                if let Some(draft) = access(s).filter(|d| i < d.folders.len()) {
                    draft.folders.remove(i);
                }
            })
            .build(k)
            .key(format!("new-extra-remove-{i}"));
        let line = row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                text(folder.path.to_string_lossy().into_owned())
                    .key("value")
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .selectable(true)
                    .wrap()
                    .grow(1.0),
            )
            .child(mode)
            .child(remove);
        let problem = draft.folder_problem(i).map(|problem| {
            text(problem)
                .key("new-extra-problem")
                .font(k.ty.small)
                .color(k.c.danger.fg)
                .wrap()
        });
        col()
            .key(format!("new-extra-{i}"))
            .w_full()
            .gap(4.0)
            .child(line)
            .children(problem)
    });
    let hint = text("The agent sees each folder at the same path as on your Mac.")
        .font(k.ty.small)
        .color(k.c.text_faint)
        .wrap();
    let add = row().child(
        Button::new("Add Folder…")
            .icon(&harbor::PLUS)
            .variant(ButtonVariant::Ghost)
            .disabled(creating)
            .on_press_tx(add_folder)
            .build(k)
            .key("new-add-folder"),
    );
    col()
        .w_full()
        .gap(6.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text("Extra folders")
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(rune::spacer())
                .child(add),
        )
        .child(hint)
        .children(rows)
        .key("new-folders")
}

/// Env files: one row each, with what it sets or what's wrong with it, and a Remove button, then
/// Add Env File…. Nothing changes while `sbx create` runs.
fn env_files<S: 'static>(
    draft: &Draft,
    k: &Kit,
    access: fn(&mut S) -> Option<&mut Draft>,
    add_env_file: fn(&mut S, &mut Tx),
) -> El {
    let creating = draft.creating;
    let rows = draft.env_files.iter().enumerate().map(|(i, file)| {
        let remove = IconButton::new(&glyphs::CLOSE)
            .variant(IconButtonVariant::Ghost)
            .label("Remove")
            .help("Remove this env file")
            .disabled(creating)
            .on_press(move |s: &mut S| {
                if let Some(draft) = access(s).filter(|d| i < d.env_files.len()) {
                    draft.env_files.remove(i);
                }
            })
            .build(k)
            .key(format!("new-env-remove-{i}"));
        let line = row()
            .w_full()
            .gap(8.0)
            .center_y()
            .child(
                text(file.path.to_string_lossy().into_owned())
                    .key("value")
                    .font(k.ty.ui)
                    .color(k.c.text_base)
                    .selectable(true)
                    .wrap()
                    .grow(1.0),
            )
            .child(remove);
        let about = match draft.env_file_problem(i) {
            Some(problem) => text(problem).key("new-env-problem").color(k.c.danger.fg),
            None => text(match &file.checked {
                Some(Ok(summary)) => summary.describe(),
                Some(Err(_)) => String::new(),
                None => "Reading…".into(),
            })
            .key("new-env-sets")
            .color(k.c.text_faint),
        };
        col()
            .key(format!("new-env-{i}"))
            .w_full()
            .gap(4.0)
            .child(line)
            .child(about.font(k.ty.small).selectable(true).wrap())
    });
    let hint = text("sbx reads each file once, when it creates the sandbox, and keeps the values with it. Pail shows only the names. In the file picker, ⇧⌘. shows hidden files, like .env.")
        .key("new-env-hint")
        .font(k.ty.small)
        .color(k.c.text_faint)
        .wrap();
    let add = row().child(
        Button::new("Add Env File…")
            .icon(&harbor::PLUS)
            .variant(ButtonVariant::Ghost)
            .disabled(creating)
            .on_press_tx(add_env_file)
            .build(k)
            .key("new-add-env-file"),
    );
    col()
        .w_full()
        .gap(6.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text("Environment variables")
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base),
                )
                .child(rune::spacer())
                .child(add),
        )
        .child(hint)
        .children(rows)
        .key("new-env-files")
}

/// CPUs and memory, side by side. Return creates and Esc cancels, as in the name field.
fn size<S: 'static>(
    draft: &Draft,
    k: &Kit,
    access: fn(&mut S) -> Option<&mut Draft>,
    cancel: fn(&mut S),
    create: fn(&mut S, &mut Tx),
) -> El {
    let host = draft.host;
    let input =
        |edit: &TextEdit, label: &str, problem: bool, lens: fn(&mut Draft) -> &mut TextEdit| {
            TextInput::new(edit)
                .label(label)
                .width(Some(120.0))
                .invalid(problem)
                .read_only(draft.creating)
                .on_edit(move |s: &mut S| lens(access(s).expect("the dialog shows a draft")))
                .on_submit(create)
                .on_key(move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                    let esc = ev.key == Key::Escape && ev.mods == Mods::default();
                    if esc {
                        cancel(s)
                    }
                    esc
                })
        };
    let cpus_problem = cpus(&draft.cpus.text, host).err();
    let memory_problem = memory(&draft.memory.text, host).err();
    let cpus_field = Field::new()
        .label("CPUs")
        .error_opt(cpus_problem.clone())
        .control(
            input(&draft.cpus, "CPUs", cpus_problem.is_some(), |d| &mut d.cpus)
                .placeholder(if host.cpus == 0 {
                    "All".to_owned()
                } else {
                    format!("All {}", host.cpus)
                })
                .build(k)
                .key("new-cpus-input"),
        )
        .build(k)
        .key("new-cpus");
    let unit = text("GB").font(k.ty.ui).color(k.c.text_faint);
    let memory_field = Field::new()
        .label("Memory")
        .error_opt(memory_problem.clone())
        .control(
            input(
                &draft.memory,
                "Memory in GB",
                memory_problem.is_some(),
                |d| &mut d.memory,
            )
            .placeholder(if host.memory_mib == 0 {
                String::new()
            } else {
                gigabytes(default_memory_mib(host))
                    .trim_end_matches(" GB")
                    .to_owned()
            })
            .trailing(unit)
            .build(k)
            .key("new-memory-input"),
        )
        .build(k)
        .key("new-memory");
    let hint = if host.cpus == 0 || host.memory_mib == 0 {
        "Leave them empty for sbx's defaults.".to_owned()
    } else {
        format!(
            "Leave them empty for sbx's defaults: all {} CPUs, and {} of this Mac's {}.",
            host.cpus,
            gigabytes(default_memory_mib(host)),
            gigabytes(host.memory_mib)
        )
    };
    col()
        .key("new-size")
        .w_full()
        .gap(8.0)
        .child(
            row()
                .w_full()
                .gap(16.0)
                // Each as wide as its error, side by side.
                .child(col().w(180.0).child(cpus_field))
                .child(col().w(180.0).child(memory_field)),
        )
        .child(
            text(hint)
                .key("new-size-hint")
                .font(k.ty.small)
                .color(k.c.text_faint)
                .wrap(),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request for `name` on `folder`, with no extra folders.
    fn request(name: &str, folder: &str) -> Request {
        Request {
            name: name.into(),
            agent: Agent::Codex.id().into(),
            workspace: folder.into(),
            folders: Vec::new(),
            clone: false,
            cpus: None,
            memory_mib: None,
            env_files: Vec::new(),
        }
    }

    #[test]
    fn suggests_codex_and_the_folder_name_in_sbx_name_form() {
        assert_eq!(
            suggested_name(Agent::Codex, Path::new("/Users/dev/code/pail")),
            "codex-pail"
        );
        assert_eq!(
            suggested_name(Agent::Codex, Path::new("/Users/dev/code/My Website")),
            "codex-my-website"
        );
        assert_eq!(
            suggested_name(Agent::Codex, Path::new("/Users/dev/code/a  b__c.d!")),
            "codex-a-b-c-d"
        );
        assert_eq!(
            suggested_name(Agent::Codex, Path::new("/Users/dev/código")),
            "codex-c-digo"
        );
        assert_eq!(suggested_name(Agent::Codex, Path::new("/")), "codex");
        let long = suggested_name(Agent::Codex, &Path::new("/x").join("a".repeat(80)));
        assert_eq!(long.len(), 63);
        for folder in [
            "/Users/dev/code/My Website",
            "/tmp/--weird--",
            "/Users/dev/日本",
        ] {
            assert_eq!(
                name_problem(&suggested_name(Agent::Codex, Path::new(folder)), &[]),
                None,
                "{folder}"
            );
        }
    }

    #[test]
    fn the_suggested_name_follows_the_agent_until_a_name_is_typed() {
        assert_eq!(
            suggested_name(Agent::Claude, Path::new("/code/My Website")),
            "claude-my-website"
        );
        let mut draft = Draft::default();
        draft.pick_agent(Agent::Claude);
        assert_eq!(draft.name.text, "", "nothing to suggest before a folder");
        draft.choose("/code/site".into());
        assert_eq!(draft.name.text, "claude-site");
        draft.pick_agent(Agent::Codex);
        assert_eq!(draft.name.text, "codex-site");
        draft.name = TextEdit::new("mine");
        draft.pick_agent(Agent::Claude);
        assert_eq!(draft.name.text, "mine", "a typed name is kept");
        assert_eq!(draft.preview().unwrap().agent, "claude");
    }

    #[test]
    fn names_follow_sbxs_rules() {
        for ok in ["ab", "codex-pail", "my.sandbox", "A1", &"a".repeat(63)] {
            assert_eq!(name_problem(ok, &[]), None, "{ok}");
        }
        for bad in [
            "",
            "a",
            "has space",
            "under_score",
            "-lead",
            "trail-",
            "a..b",
            "a.-b",
            "default",
            "Default",
            &"a".repeat(64),
        ] {
            assert!(
                name_problem(bad, &[]).is_some(),
                "{bad:?} should be refused"
            );
        }
    }

    #[test]
    fn a_listed_name_is_taken() {
        let taken = [Sandbox {
            name: "codex-pail".into(),
            ..Sandbox::default()
        }];
        assert_eq!(
            name_problem("codex-pail", &taken).as_deref(),
            Some("A sandbox named codex-pail already exists.")
        );
    }

    #[test]
    fn the_command_quotes_what_terminal_would_need_quoted() {
        assert_eq!(
            command(&request("codex-pail", "/Users/dev/pail")),
            "sbx create --name codex-pail codex /Users/dev/pail"
        );
        assert_eq!(
            command(&request("codex-my-website", "/Users/dev/My Website")),
            "sbx create --name codex-my-website codex '/Users/dev/My Website'"
        );
        assert_eq!(
            command(&request("x", "/Users/dev/it's")),
            r"sbx create --name x codex '/Users/dev/it'\''s'"
        );
        let with_folders = Request {
            folders: vec![
                Folder {
                    path: "/Users/dev/My Docs".into(),
                    read_only: true,
                },
                Folder {
                    path: "/Users/dev/out".into(),
                    read_only: false,
                },
            ],
            ..request("codex-site", "/Users/dev/site")
        };
        assert_eq!(
            command(&with_folders),
            "sbx create --name codex-site codex /Users/dev/site '/Users/dev/My Docs:ro' /Users/dev/out"
        );
    }

    #[test]
    fn cpus_go_from_one_to_all_the_macs() {
        let host = Host {
            cpus: 8,
            memory_mib: 16 * 1024,
        };
        assert_eq!(cpus("", host), Ok(None), "empty leaves it to sbx");
        assert_eq!(cpus(" 4 ", host), Ok(Some(4)));
        assert_eq!(cpus("8", host), Ok(Some(8)));
        for bad in ["0", "9", "-1", "2.5", "four"] {
            assert_eq!(cpus(bad, host), Err("Use 1 to 8.".into()), "{bad:?}");
        }
        let unknown = Host::default();
        assert_eq!(cpus("64", unknown), Ok(Some(64)), "no upper limit unknown");
        assert!(cpus("0", unknown).is_err());
    }

    #[test]
    fn memory_goes_from_half_a_gb_to_all_the_macs() {
        let host = Host {
            cpus: 8,
            memory_mib: 16 * 1024,
        };
        assert_eq!(memory("", host), Ok(None), "empty leaves it to sbx");
        assert_eq!(memory("8", host), Ok(Some(8192)));
        assert_eq!(memory("0.5", host), Ok(Some(512)));
        assert_eq!(memory(".5", host), Ok(Some(512)));
        assert_eq!(memory("1.5", host), Ok(Some(1536)));
        assert_eq!(memory("16", host), Ok(Some(16384)));
        for bad in ["0.4", "16.5", "0", "-1", "8g", "lots", "NaN", "inf"] {
            assert_eq!(
                memory(bad, host),
                Err("Use 0.5 to 16 GB.".into()),
                "{bad:?}"
            );
        }
        assert_eq!(memory("64", Host::default()), Ok(Some(65536)));
        assert_eq!(
            default_memory_mib(host),
            8192,
            "sbx gives half the Mac's memory"
        );
        let small = Host {
            cpus: 1,
            memory_mib: 768,
        };
        assert_eq!(default_memory_mib(small), 512, "and at least 512 MiB");
        let big = Host {
            cpus: 1,
            memory_mib: 128 * 1024,
        };
        assert_eq!(default_memory_mib(big), 32 * 1024, "and at most 32 GiB");
        assert_eq!(gigabytes(1536), "1.5 GB");
    }

    #[test]
    fn sizes_go_to_sbx_as_people_would_write_them() {
        let sized = |cpus, memory_mib| {
            command(&Request {
                cpus,
                memory_mib,
                ..request("box", "/code")
            })
        };
        assert_eq!(
            sized(Some(4), Some(8192)),
            "sbx create --name box --cpus 4 --memory 8g codex /code"
        );
        assert_eq!(
            sized(None, Some(1536)),
            "sbx create --name box --memory 1536m codex /code"
        );
        assert_eq!(sized(None, None), "sbx create --name box codex /code");
    }

    #[test]
    fn extra_folders_start_read_only_and_must_be_ones_sbx_can_take() {
        let mut draft = Draft {
            name: TextEdit::new("my-box"),
            ..Draft::default()
        };
        draft.choose("/code/site".into());
        draft.add_folder("/code/docs".into());
        assert!(draft.folders[0].read_only, "read-only to begin with");
        assert_eq!(draft.folder_problem(0), None);

        draft.add_folder("/code/a:b".into());
        draft.add_folder("/code/site".into());
        draft.add_folder("/code/docs".into());
        assert_eq!(
            draft.folder_problem(1).as_deref(),
            Some("sbx can't take a folder with a colon in its path.")
        );
        assert_eq!(
            draft.folder_problem(2).as_deref(),
            Some("This is the sandbox's own folder.")
        );
        assert_eq!(
            draft.folder_problem(3).as_deref(),
            Some("This folder is already added."),
            "the second of the same folder"
        );
        assert_eq!(
            draft.to_create(&[]),
            None,
            "Create waits while any is refused"
        );

        draft.folders.truncate(1);
        draft.folders[0].read_only = false;
        assert_eq!(
            draft.to_create(&[]),
            Some(Request {
                folders: vec![Folder {
                    path: "/code/docs".into(),
                    read_only: false,
                }],
                ..request("my-box", "/code/site")
            })
        );
    }

    #[test]
    fn picking_a_folder_suggests_a_name_unless_one_was_typed() {
        let mut draft = Draft {
            name: TextEdit::new("typed-first"),
            ..Draft::default()
        };
        draft.choose("/code/zero".into());
        assert_eq!(
            draft.name.text, "typed-first",
            "a name typed before the folder is kept"
        );

        let mut draft = Draft::default();
        draft.choose("/code/one".into());
        assert_eq!(
            draft.name.text, "codex-one",
            "an empty name takes the suggestion"
        );
        draft.choose("/code/two".into());
        assert_eq!(
            draft.name.text, "codex-two",
            "an untouched name follows the folder"
        );
        draft.name = TextEdit::new("mine");
        draft.choose("/code/three".into());
        assert_eq!(
            (draft.name.text.as_str(), draft.folder.as_deref()),
            ("mine", Some(Path::new("/code/three")))
        );
    }

    #[test]
    fn creates_only_a_complete_valid_form_once() {
        let taken = [Sandbox {
            name: "codex-pail".into(),
            ..Sandbox::default()
        }];
        let mut draft = Draft {
            name: TextEdit::new("my-box"),
            ..Draft::default()
        };
        assert_eq!(draft.to_create(&taken), None, "no folder yet");
        draft.choose("/code/pail".into());
        assert_eq!(
            draft.to_create(&taken),
            Some(request("my-box", "/code/pail"))
        );
        draft.name = TextEdit::new("codex-pail");
        assert_eq!(draft.to_create(&taken), None, "a taken name");
        draft.name = TextEdit::new(" my-box ");
        assert_eq!(
            draft.to_create(&taken),
            Some(request("my-box", "/code/pail")),
            "trimmed"
        );

        draft.creating = true;
        assert_eq!(draft.to_create(&taken), None, "already creating");
    }
}
