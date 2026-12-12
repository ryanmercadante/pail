//! The New Sandbox dialog: a name, a folder picked in the native folder picker (which suggests a
//! name when none was typed), the agent, and a closed More options section with clone mode and
//! extra folders, with the `sbx create` command Create runs.

use std::path::{Path, PathBuf};

use rune::{El, Key, KeyEvent, Mods, ScrollSpec, TextEdit, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, Callout, Checkbox, Collapsible, Dialog, Field, IconButton,
    IconButtonVariant, Kit, Loader, SegmentedControl, TextInput, glyphs,
};

use crate::cli::shell::quoted;
use crate::sandbox::{Folder, Request, Sandbox};

/// Every new sandbox runs Codex for now.
pub const AGENT: &str = "codex";
const AGENT_LABEL: &str = "Codex";

/// The form's contents. The app keeps one while the form is up.
#[derive(Default)]
pub struct Draft {
    pub name: TextEdit,
    pub folder: Option<PathBuf>,
    /// The name last suggested for a folder, so picking another can tell whether it was edited.
    suggested: String,
    /// More options is open. It starts closed, and closing it keeps what's in it.
    pub more: bool,
    /// The folder is the top of a Git repository, so clone mode can be offered.
    pub repo: bool,
    /// Clone mode was asked for. It only counts while the folder is a repository.
    pub clone: bool,
    /// Extra folders, in the order they were added.
    pub folders: Vec<Folder>,
    /// `sbx create` is running. The form stays up, unchangeable, until it answers.
    pub creating: bool,
    /// Why the last Create failed, shown until the next one.
    pub error: Option<String>,
}

impl Draft {
    /// Sets the folder. The name follows it while it's empty or still the last suggestion, so a
    /// name typed first is kept.
    pub fn choose(&mut self, folder: PathBuf) {
        let suggested = suggested_name(&folder);
        if self.name.text.trim().is_empty() || self.name.text == self.suggested {
            self.name = TextEdit::new(suggested.clone());
        }
        self.suggested = suggested;
        self.folder = Some(folder);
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
            // sbx reads `PATH:TARGET:ro`, so a colon would start a sandbox path or an option.
            Some("sbx can't take a folder with a colon in its path.".into())
        } else if self.folder.as_ref() == Some(path) {
            Some("This is the sandbox's own folder.".into())
        } else if self.folders[..i].iter().any(|f| f.path == *path) {
            Some("This folder is already added.".into())
        } else {
            None
        }
    }

    /// Clone mode is asked for and the folder is a repository.
    pub fn cloning(&self) -> bool {
        self.clone && self.repo
    }

    /// What to create, when the form is complete, valid and not already creating.
    pub fn to_create(&self, taken: &[Sandbox]) -> Option<Request> {
        let name = self.name.text.trim();
        let ready = !self.creating
            && name_problem(name, taken).is_none()
            && (0..self.folders.len()).all(|i| self.folder_problem(i).is_none());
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
                agent: AGENT.to_owned(),
                workspace,
                folders: self.folders.clone(),
                clone: self.cloning(),
            })
    }
}

/// `codex-<folder>`, as `sbx` names a sandbox by default, with the folder lowercased and each run
/// of anything but ASCII letters and digits turned into one hyphen, so it's always a valid name.
pub fn suggested_name(folder: &Path) -> String {
    let base = folder
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let mut name = format!("{AGENT}-");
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
    pub add_folder: fn(&mut S, &mut Tx),
    /// Runs `sbx create`.
    pub create: fn(&mut S, &mut Tx),
}

/// The form as a modal dialog on `layer`. Cancel, Esc and a click outside close it, except while
/// `sbx create` runs. `signed_out` says no OpenAI account is set up, so Codex would start signed
/// out.
pub fn dialog<S: 'static>(
    draft: &Draft,
    taken: &[Sandbox],
    signed_out: bool,
    k: &Kit,
    layer: &mut Vec<El>,
    actions: Actions<S>,
) {
    let Actions {
        access,
        cancel,
        choose,
        add_folder,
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
        .label("Folder")
        .control(
            row()
                .w_full()
                .gap(12.0)
                .center_y()
                .child(folder_value.grow(1.0))
                .child(
                    Button::new("Choose…")
                        .disabled(creating)
                        .on_press_tx(choose)
                        .build(k)
                        .key("new-choose"),
                ),
        )
        .build(k)
        .key("new-folder");
    let name_field = Field::new()
        .label("Name")
        .error_opt(problem.clone())
        .control(
            TextInput::new(&draft.name)
                .label("Name")
                .placeholder("my-sandbox")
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
    let agent_value = col().w_full().gap(4.0)
        .child(value(AGENT_LABEL.into(), k.c.text_base))
        .children(signed_out.then(|| {
            text("Codex will start signed out. Set up an OpenAI account in Settings ▸ Accounts (⌘,) first.")
                .key("new-signed-out").font(k.ty.small).color(k.c.warning.fg).wrap()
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
                .child(folders(draft, k, access, add_folder)),
        )
        .build(k)
        .key("new-more");
    let preview = draft.preview().map(|request| {
        Field::new()
            .label("Creates it with")
            .control(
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
    let fields = col()
        .key("new-sandbox")
        .w_full()
        .padding(20.0)
        .gap(16.0)
        .child(name_field)
        .child(folder_row)
        .child(agent)
        .child(more)
        .children(preview)
        .children(error);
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
        Button::new("Create")
            .variant(ButtonVariant::Submit)
            .disabled(!ready)
            .on_press_tx(create)
    };
    let actions = row()
        .w_full()
        .padding(12.0)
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
        .child(create_button.build(k).key("new-create"));

    Dialog::new("new-sandbox-dialog", "New Sandbox")
        .open(true)
        .width(520.0)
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
    let checkbox = Checkbox::new(draft.cloning())
        .label("Work on a clone of the repository")
        .disabled(draft.creating || !draft.repo)
        .on_toggle(move |s: &mut S| {
            if let Some(draft) = access(s).filter(|d| d.repo && !d.creating) {
                draft.clone = !draft.clone
            }
        })
        .build(k)
        .key("new-clone");
    col().w_full().gap(4.0).child(checkbox).child(
        text(about)
            .key("new-clone-about")
            .font(k.ty.small)
            .color(k.c.text_faint)
            .selectable(true)
            .wrap()
            .pl(28.0),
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
            .disabled(creating)
            .on_press_tx(add_folder)
            .build(k)
            .key("new-add-folder"),
    );
    Field::new()
        .label("Extra folders")
        .control(
            col()
                .w_full()
                .gap(8.0)
                .child(hint)
                .children(rows)
                .child(add),
        )
        .build(k)
        .key("new-folders")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A request for `name` on `folder`, with no extra folders.
    fn request(name: &str, folder: &str) -> Request {
        Request {
            name: name.into(),
            agent: AGENT.into(),
            workspace: folder.into(),
            folders: Vec::new(),
            clone: false,
        }
    }

    #[test]
    fn suggests_codex_and_the_folder_name_in_sbx_name_form() {
        assert_eq!(
            suggested_name(Path::new("/Users/dev/code/pail")),
            "codex-pail"
        );
        assert_eq!(
            suggested_name(Path::new("/Users/dev/code/My Website")),
            "codex-my-website"
        );
        assert_eq!(
            suggested_name(Path::new("/Users/dev/code/a  b__c.d!")),
            "codex-a-b-c-d"
        );
        assert_eq!(
            suggested_name(Path::new("/Users/dev/código")),
            "codex-c-digo"
        );
        assert_eq!(suggested_name(Path::new("/")), "codex");
        let long = suggested_name(&Path::new("/x").join("a".repeat(80)));
        assert_eq!(long.len(), 63);
        for folder in [
            "/Users/dev/code/My Website",
            "/tmp/--weird--",
            "/Users/dev/日本",
        ] {
            assert_eq!(
                name_problem(&suggested_name(Path::new(folder)), &[]),
                None,
                "{folder}"
            );
        }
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
