//! The sandboxes `sbx ls` last reported, and what the detail card shows while there are none to
//! pick from: loading, an empty inventory, or a failed listing.

use rune::{El, Tx};
use rune_kit::{Button, Kit};

use crate::ui::notice;
use crate::sandbox::Sandbox;

#[derive(Clone, Debug, PartialEq)]
pub enum Inventory {
    /// `sbx ls` hasn't answered yet, or the CLI isn't ready to ask.
    Loading,
    /// What `sbx ls` listed, possibly nothing.
    Loaded(Vec<Sandbox>),
    /// `sbx ls` failed; what it said.
    Failed(String),
}

impl Inventory {
    /// The listed sandboxes, or none while loading or failed.
    pub fn sandboxes(&self) -> &[Sandbox] {
        match self {
            Inventory::Loaded(list) => list,
            _ => &[],
        }
    }
}

/// The card for an inventory with nothing to select. `reload` lists again.
pub fn view<S: 'static>(inventory: &Inventory, k: &Kit, reload: impl Fn(&mut S, &mut Tx) + 'static) -> El {
    match inventory {
        Inventory::Loading => notice::loading(k, "inventory", "Loading sandboxes…"),
        Inventory::Loaded(_) => notice::message(k, "inventory", "No sandboxes yet",
            "Sandboxes you create with sbx in Terminal appear in this list.",
            None, Button::new("Check again").on_press_tx(reload).build(k).key("inventory-reload")),
        Inventory::Failed(message) => notice::message(k, "inventory", "Couldn't list sandboxes",
            "Asking sbx for your sandboxes failed:", Some(message),
            Button::new("Retry").on_press_tx(reload).build(k).key("inventory-reload")),
    }
}
