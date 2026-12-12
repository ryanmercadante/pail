//! The New Sandbox dialog: a name, a folder picked in the native folder picker (which suggests a
//! name when none was typed), the agent, and a closed More options section, with the `sbx create`
//! command Create runs.

use std::path::{Path, PathBuf};

use rune::{El, Key, KeyEvent, Mods, TextEdit, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, Callout, Collapsible, Dialog, Field, Kit, Loader, TextInput,
};

use crate::cli::shell::quoted;
use crate::sandbox::Sandbox;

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

    /// The name and folder to create, when the form is complete, valid and not already creating.
    pub fn to_create(&self, taken: &[Sandbox]) -> Option<(String, PathBuf)> {
        let name = self.name.text.trim();
        let ready = !self.creating && name_problem(name, taken).is_none();
        self.folder
            .clone()
            .filter(|_| ready)
            .map(|folder| (name.to_owned(), folder))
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
pub fn command(name: &str, folder: &Path) -> String {
    format!(
        "sbx create --name {} {AGENT} {}",
        quoted(name),
        quoted(&folder.to_string_lossy())
    )
}

/// What the form does, in the app's state.
pub struct Actions<S> {
    /// Reaches the draft.
    pub access: fn(&mut S) -> Option<&mut Draft>,
    /// Closes the form, except while `sbx create` runs.
    pub cancel: fn(&mut S),
    /// Picks a folder.
    pub choose: fn(&mut S, &mut Tx),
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
        .build(k)
        .key("new-more");
    let preview = draft
        .folder
        .as_deref()
        .filter(|_| !name.is_empty())
        .map(|folder| {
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
                            text(command(name, folder))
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
    let body = col()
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

#[cfg(test)]
mod tests {
    use super::*;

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
            command("codex-pail", Path::new("/Users/dev/pail")),
            "sbx create --name codex-pail codex /Users/dev/pail"
        );
        assert_eq!(
            command("codex-my-website", Path::new("/Users/dev/My Website")),
            "sbx create --name codex-my-website codex '/Users/dev/My Website'"
        );
        assert_eq!(
            command("x", Path::new("/Users/dev/it's")),
            r"sbx create --name x codex '/Users/dev/it'\''s'"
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
            Some(("my-box".into(), "/code/pail".into()))
        );
        draft.name = TextEdit::new("codex-pail");
        assert_eq!(draft.to_create(&taken), None, "a taken name");
        draft.name = TextEdit::new(" my-box ");
        assert_eq!(
            draft.to_create(&taken),
            Some(("my-box".into(), "/code/pail".into())),
            "trimmed"
        );

        draft.creating = true;
        assert_eq!(draft.to_create(&taken), None, "already creating");
    }
}
