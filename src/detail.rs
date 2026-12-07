//! The detail card's contents: the selected sandbox's name, status, workspace and agent.

use rune::{El, TextStyle, col, row, text};
use rune_kit::Kit;

use crate::sandbox::Sandbox;
use crate::status;

pub fn view(sandbox: Option<&Sandbox>, k: &Kit) -> El {
    let Some(s) = sandbox else {
        return row().w_full().h_full().center()
            .child(text("No sandbox selected").key("detail-empty").font(k.ty.ui).color(k.c.text_faint));
    };
    let title = TextStyle { size: 18.0, ..k.ty.ui_medium };
    let field = |key: &str, label: &str, value: &str, ink| {
        col().key(key).gap(2.0)
            .child(text(label.to_owned()).font(k.ty.small).color(k.c.text_faint))
            .child(text(value.to_owned()).key("value").font(k.ty.ui).color(ink).wrap())
    };
    let workspace = match s.workspace {
        Some(path) => field("detail-workspace", "Workspace", path, k.c.text_base),
        None => field("detail-workspace", "Workspace", "None", k.c.text_faint),
    };
    col().key("detail-sandbox").w_full().padding(24.0).gap(16.0)
        .child(col().gap(6.0)
            .child(text(s.name.to_owned()).key("detail-name").font(title).color(k.c.text_base).wrap())
            .child(row().child(status::badge(s.status, k))))
        .child(workspace)
        .child(field("detail-agent", "Agent", s.agent, k.c.text_base))
}
