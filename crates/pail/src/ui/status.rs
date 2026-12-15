//! A sandbox's status as `sbx ls --json` reports it, shown as a coloured mark and a label.

use rune::{El, el, row, text};
use rune_kit::{Kit, Loader};

/// How a status reads at a glance. Docker documents only `running` and `stopped`. `creating`,
/// `starting`, `stopping` and `failed` are names found in the `sbx` v0.55.0 binary; `removing`
/// and `error` are guesses. Step 6 checks them against real output.
#[derive(Debug, PartialEq)]
enum Tone {
    Running,
    Busy,
    Failed,
    Stale,
    Idle,
}

fn tone(status: &str) -> Tone {
    match status {
        "running" => Tone::Running,
        "stale" => Tone::Stale,
        "creating" | "starting" | "stopping" | "removing" => Tone::Busy,
        "failed" | "error" => Tone::Failed,
        // `stopped`, and anything unrecognised, so a new status still shows quietly.
        _ => Tone::Idle,
    }
}

/// `running` reads as "Running".
fn label(status: &str) -> String {
    let mut chars = status.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// A green dot while running, an amber turning ring while the sandbox changes state, a red dot
/// when it failed, and a grey dot otherwise, each followed by the status in the same colour.
pub fn badge(status: &str, k: &Kit) -> El {
    let dot = |color| el().size(6.0, 6.0).radius(3.0).fill(color);
    let (mark, ink) = match tone(status) {
        Tone::Running => (dot(k.c.success.icon), k.c.success.fg),
        Tone::Busy => (
            Loader::new().size(10.0).color(k.c.warning.icon).build(k),
            k.c.warning.fg,
        ),
        Tone::Stale => (dot(k.c.warning.icon), k.c.warning.fg),
        Tone::Failed => (dot(k.c.danger.icon), k.c.danger.fg),
        Tone::Idle => (dot(k.c.text_faint), k.c.text_faint),
    };
    row()
        .key("sandbox-status")
        .gap(5.0)
        .center_y()
        .child(row().size(10.0, 10.0).center().child(mark))
        .child(text(label(status)).font(k.ty.small).color(ink))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn statuses_read_as_running_changing_failed_or_idle() {
        assert_eq!(tone("running"), Tone::Running);
        for s in ["creating", "starting", "stopping", "removing"] {
            assert_eq!(tone(s), Tone::Busy, "{s}");
        }
        assert_eq!(tone("failed"), Tone::Failed);
        for s in ["stopped", "paused", "", "something-new"] {
            assert_eq!(tone(s), Tone::Idle, "{s}");
        }
    }

    #[test]
    fn a_status_label_is_capitalised() {
        assert_eq!(label("running"), "Running");
        assert_eq!(label(""), "");
    }
}
