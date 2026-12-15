//! Removing a stopped sandbox: a dialog that names what goes and what stays, and removes it only
//! once its name is typed. `sbx rm` deletes the sandbox and everything kept only inside it; the
//! workspace folders on the Mac stay.

use rune::{El, Key, KeyEvent, Mods, TextEdit, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Callout, Dialog, Field, Kit, Loader, TextInput};

use pail_core::sandbox::Sandbox;

/// The sandbox being removed, and the confirmation typed for it.
pub struct Removal {
    pub name: String,
    pub workspaces: Vec<String>,
    pub typed: TextEdit,
    /// `sbx rm` is running. The dialog stays up, unchangeable, until it answers.
    pub removing: bool,
    /// Why the last try failed, shown until the next one.
    pub error: Option<String>,
}

impl Removal {
    pub fn new(sandbox: &Sandbox) -> Removal {
        Removal {
            name: sandbox.name.clone(),
            workspaces: sandbox.folders(),
            typed: TextEdit::default(),
            removing: false,
            error: None,
        }
    }

    /// The sandbox's name has been typed, exactly, and it isn't already being removed.
    pub fn confirmed(&self) -> bool {
        !self.removing && self.typed.text.trim() == self.name
    }
}

/// What the dialog does, in the app's state.
pub struct Actions<S> {
    /// Reaches the removal under way.
    pub access: fn(&mut S) -> Option<&mut Removal>,
    /// Closes the dialog, except while removing.
    pub cancel: fn(&mut S),
    /// Runs `sbx rm`, once confirmed.
    pub remove: fn(&mut S, &mut Tx),
}

/// The dialog on `layer`. Cancel, Esc and a click outside close it, except while `sbx rm` runs.
pub fn dialog<S: 'static>(
    removal: &Removal,
    combined: bool,
    k: &Kit,
    layer: &mut Vec<El>,
    actions: Actions<S>,
) {
    let Actions {
        access,
        cancel,
        remove,
    } = actions;
    let removing = removal.removing;
    let strong = text(removal.name.clone())
        .font(k.ty.mono)
        .color(k.c.text_base)
        .selectable(true)
        .wrap();
    let say = |t: String| text(t).font(k.ty.ui).color(k.c.text_muted).wrap();
    let kept = match removal.workspaces.as_slice() {
        [] => None,
        [one] => Some(format!("The files in {one} stay on your Mac.")),
        many => Some(format!(
            "The files in these folders stay on your Mac:\n{}",
            many.join("\n")
        )),
    };
    let field = Field::new()
        .label(format!("Type {} to confirm", removal.name))
        .control(
            TextInput::new(&removal.typed)
                .label("Sandbox name")
                .height(36.0)
                .width(None)
                .read_only(removing)
                .on_edit(move |s: &mut S| &mut access(s).expect("the dialog shows a removal").typed)
                // Return removes, as the default button would, once confirmed.
                .on_submit(remove)
                // The field would otherwise keep Esc to itself.
                .on_key(move |s: &mut S, ev: &KeyEvent, _: &mut Tx| {
                    let esc = ev.key == Key::Escape && ev.mods == Mods::default();
                    if esc {
                        cancel(s)
                    }
                    esc
                })
                .build(k)
                .key("remove-name"),
        )
        .build(k);
    let error = removal.error.as_ref().map(|message| {
        Callout::danger()
            .title("Couldn't remove the sandbox")
            .description(message.clone())
            .role("alert")
            .build(k)
            .key("remove-error")
    });
    let body = col().key("remove-sandbox").w_full().padding(20.0).gap(12.0)
        .child(strong.key("remove-title"))
        .child(say("Removing deletes the sandbox and everything kept only inside it, such as tools installed in it and its agent's own history. It can't be undone.".into()).key("remove-what"))
        .children(kept.map(|t| say(t).key("remove-kept").selectable(true)))
        .child(field)
        .children(error);

    let remove_button = if removing {
        Button::new("Removing…")
            .variant(ButtonVariant::Loading)
            .leading(Loader::new().size(12.0).build(k))
    } else {
        Button::new("Remove")
            .variant(ButtonVariant::Danger)
            .disabled(!removal.confirmed())
            .on_press_tx(remove)
    };
    let footer = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .justify_end()
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .disabled(removing)
                .on_press(cancel)
                .build(k)
                .key("remove-cancel"),
        )
        .child(remove_button.build(k).key("remove-confirm"));

    Dialog::new(
        "remove-dialog",
        if combined {
            "Remove Sandbox from This Mac"
        } else {
            "Remove Sandbox"
        },
    )
    .open(true)
    .width(510.0)
    .fit()
    .close_disabled(removing)
    .on_close(cancel)
    .child(body)
    .footer(footer)
    .build(k, layer);
}
