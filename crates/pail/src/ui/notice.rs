//! The centred messages the detail card shows instead of a sandbox: a ring while something
//! loads, or a title and explanation with an optional copyable block and buttons.

use super::harbor;
use rune::{El, ScrollSpec, TextStyle, col, row, text};
use rune_kit::{Kit, Loader};

/// The tallest a copyable block gets before it scrolls, so the buttons below it stay in the card.
const CODE_MAX_H: f32 = 90.0;

/// A ring and `label`, keyed `key` with the label at `key/title`.
pub fn loading(k: &Kit, key: &str, label: &str) -> El {
    centered(
        key,
        row()
            .w_full()
            .gap(8.0)
            .center()
            .child(Loader::new().size(14.0).build(k))
            .child(
                text(label.to_owned())
                    .key("title")
                    .font(k.ty.ui)
                    .color(k.c.text_muted),
            ),
    )
}

/// Keyed `key`, with the title at `key/title` and the block at `key/code`. The block is
/// selectable, so commands and errors can be copied.
pub fn message(k: &Kit, key: &str, title: &str, body: &str, code: Option<&str>, actions: El) -> El {
    let illustrated = code.is_none_or(|t| t.lines().count() <= 2 && t.len() < 140);
    let code = code.map(|t| {
        col()
            .w_full()
            .max_h(CODE_MAX_H)
            .radius(6.0)
            .fill(k.c.bg_deep)
            .border(1.0, k.c.border_muted)
            .scroll(ScrollSpec::default())
            .child(
                col().w_full().padding(10.0).child(
                    text(t.to_owned())
                        .key("code")
                        .font(k.ty.mono)
                        .color(k.c.text_base)
                        .selectable(true)
                        .wrap(),
                ),
            )
    });
    centered(
        key,
        col()
            .w_full()
            .gap(14.0)
            .children(illustrated.then(|| {
                harbor::coast(k.dark)
                    .w_full()
                    .aspect_ratio(200.0 / 68.0)
                    .radius(12.0)
            }))
            .child(
                text(title.to_owned())
                    .key("title")
                    .font(
                        TextStyle {
                            size: 22.0,
                            ..k.ty.ui_medium
                        }
                        .lh(26.0),
                    )
                    .color(k.c.text_base)
                    .wrap(),
            )
            .child(
                text(body.to_owned())
                    .font(k.ty.ui)
                    .color(k.c.text_muted)
                    .wrap(),
            )
            .children(code)
            .child(
                row()
                    .w_full()
                    .flex_wrap()
                    .gap(12.0)
                    .center_y()
                    .child(actions),
            ),
    )
}

fn centered(key: &str, content: El) -> El {
    row()
        .key(key)
        .w_full()
        .min_h(300.0)
        .center()
        .padding(24.0)
        .child(col().w_full().max_w(420.0).child(content))
}
