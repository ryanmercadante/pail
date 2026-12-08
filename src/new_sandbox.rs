//! The New Sandbox dialog: a name, a folder picked in the native folder picker (which suggests a
//! name when none was typed), and the agent, with the `sbx create` command they add up to.
//! Nothing runs from here yet; Create comes next.

use std::path::{Path, PathBuf};

use rune::{El, Key, KeyEvent, Mods, TextEdit, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Dialog, Field, Kit, TextInput};

use crate::sandbox::Sandbox;

/// Every new sandbox runs Codex for now.
pub const AGENT: &str = "codex";
const AGENT_LABEL: &str = "Codex";

/// The form's contents.
#[derive(Default)]
pub struct Draft {
    open: bool,
    pub name: TextEdit,
    pub folder: Option<PathBuf>,
    /// The name last suggested for a folder, so picking another can tell whether it was edited.
    suggested: String,
}

impl Draft {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Opens an empty form.
    pub fn open(&mut self) {
        *self = Draft { open: true, ..Draft::default() };
    }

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

    /// Closes the form, dropping what was in it.
    pub fn close(&mut self) {
        *self = Draft::default();
    }
}

/// `codex-<folder>`, as `sbx` names a sandbox by default, with the folder lowercased and each run
/// of anything but ASCII letters and digits turned into one hyphen, so it's always a valid name.
pub fn suggested_name(folder: &Path) -> String {
    let base = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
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
    } else if name.split('.').any(|part| !part.starts_with(alnum) || !part.ends_with(alnum)) {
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
    format!("sbx create --name {} {AGENT} {}", quoted(name), quoted(&folder.to_string_lossy()))
}

fn quoted(arg: &str) -> String {
    let plain = !arg.is_empty() && arg.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:@%+=,~".contains(c));
    if plain { arg.to_owned() } else { format!("'{}'", arg.replace('\'', r"'\''")) }
}

/// The form as a modal dialog on `layer`, while the draft is open. `access` reaches the
/// draft in the app's state, `choose` picks another folder, and `cancel` closes it, as do Esc and
/// a click outside.
pub fn dialog<S: 'static>(
    draft: &Draft,
    taken: &[Sandbox],
    k: &Kit,
    layer: &mut Vec<El>,
    access: fn(&mut S) -> &mut Draft,
    choose: impl Fn(&mut S, &mut Tx) + 'static,
    cancel: fn(&mut S),
) {
    if !draft.is_open() { return }
    let name = draft.name.text.trim();
    // An empty name isn't an error yet: it's where the form starts.
    let problem = if name.is_empty() { None } else { name_problem(name, taken) };
    let value = |t: String, ink| text(t).key("value").font(k.ty.ui).color(ink).selectable(true).wrap();

    let folder_value = match &draft.folder {
        Some(folder) => value(folder.to_string_lossy().into_owned(), k.c.text_base),
        None => value("No folder chosen".into(), k.c.text_faint),
    };
    let folder_row = Field::new().label("Folder")
        .control(row().w_full().gap(12.0).center_y()
            .child(folder_value.grow(1.0))
            .child(Button::new("Choose…").on_press_tx(choose).build(k).key("new-choose")))
        .build(k).key("new-folder");
    let name_field = Field::new().label("Name").error_opt(problem.clone())
        .control(TextInput::new(&draft.name).label("Name").placeholder("my-sandbox").width(None).invalid(problem.is_some())
            .on_edit(move |s: &mut S| &mut access(s).name)
            // The field would otherwise keep Esc to itself.
            .on_key(move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                let esc = ev.key == Key::Escape && ev.mods == Mods::default();
                if esc { access(s).close() }
                esc
            })
            .build(k).key("new-name"))
        .build(k);
    let agent = Field::new().label("Agent").control(value(AGENT_LABEL.into(), k.c.text_base)).build(k).key("new-agent");
    // Once there's something to create.
    let preview = draft.folder.as_deref().filter(|_| !name.is_empty()).map(|folder| {
        Field::new().label("Creates it with")
            .control(col().w_full().padding(10.0).radius(6.0).fill(k.c.bg_deep).border(1.0, k.c.border_muted)
                .child(text(command(name, folder)).key("value").font(k.ty.mono).color(k.c.text_base).selectable(true).wrap()))
            .build(k).key("new-command")
    });
    let body = col().key("new-sandbox").w_full().padding(20.0).gap(16.0)
        .child(name_field)
        .child(folder_row)
        .child(agent)
        .children(preview);
    let actions = row().w_full().padding(12.0).gap(8.0).justify_end()
        .child(Button::new("Cancel").variant(ButtonVariant::Ghost).on_press(cancel).build(k).key("new-cancel"));

    Dialog::new("new-sandbox-dialog", "New Sandbox")
        .open(true)
        .width(520.0)
        .fit()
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
        assert_eq!(suggested_name(Path::new("/Users/dev/code/pail")), "codex-pail");
        assert_eq!(suggested_name(Path::new("/Users/dev/code/My Website")), "codex-my-website");
        assert_eq!(suggested_name(Path::new("/Users/dev/code/a  b__c.d!")), "codex-a-b-c-d");
        assert_eq!(suggested_name(Path::new("/Users/dev/código")), "codex-c-digo");
        assert_eq!(suggested_name(Path::new("/")), "codex");
        let long = suggested_name(&Path::new("/x").join("a".repeat(80)));
        assert_eq!(long.len(), 63);
        for folder in ["/Users/dev/code/My Website", "/tmp/--weird--", "/Users/dev/日本"] {
            assert_eq!(name_problem(&suggested_name(Path::new(folder)), &[]), None, "{folder}");
        }
    }

    #[test]
    fn names_follow_sbxs_rules() {
        for ok in ["ab", "codex-pail", "my.sandbox", "A1", &"a".repeat(63)] {
            assert_eq!(name_problem(ok, &[]), None, "{ok}");
        }
        for bad in ["", "a", "has space", "under_score", "-lead", "trail-", "a..b", "a.-b", "default", "Default", &"a".repeat(64)] {
            assert!(name_problem(bad, &[]).is_some(), "{bad:?} should be refused");
        }
    }

    #[test]
    fn a_listed_name_is_taken() {
        let taken = [Sandbox { name: "codex-pail".into(), ..Sandbox::default() }];
        assert_eq!(name_problem("codex-pail", &taken).as_deref(), Some("A sandbox named codex-pail already exists."));
    }

    #[test]
    fn the_command_quotes_what_terminal_would_need_quoted() {
        assert_eq!(command("codex-pail", Path::new("/Users/dev/pail")), "sbx create --name codex-pail codex /Users/dev/pail");
        assert_eq!(command("codex-my-website", Path::new("/Users/dev/My Website")), "sbx create --name codex-my-website codex '/Users/dev/My Website'");
        assert_eq!(command("x", Path::new("/Users/dev/it's")), r"sbx create --name x codex '/Users/dev/it'\''s'");
    }

    #[test]
    fn picking_a_folder_suggests_a_name_unless_one_was_typed() {
        let mut draft = Draft::default();
        draft.open();
        draft.name = TextEdit::new("typed-first");
        draft.choose("/code/zero".into());
        assert_eq!(draft.name.text, "typed-first", "a name typed before the folder is kept");

        draft.open();
        draft.choose("/code/one".into());
        assert_eq!(draft.name.text, "codex-one", "an empty name takes the suggestion");
        draft.choose("/code/two".into());
        assert_eq!(draft.name.text, "codex-two", "an untouched name follows the folder");
        draft.name = TextEdit::new("mine");
        draft.choose("/code/three".into());
        assert_eq!((draft.name.text.as_str(), draft.folder.as_deref()), ("mine", Some(Path::new("/code/three"))));
        draft.close();
        assert!(!draft.is_open());
        draft.open();
        assert_eq!((draft.name.text.as_str(), draft.folder.as_deref()), ("", None), "a fresh form starts empty");
    }
}
