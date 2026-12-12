//! A sandbox as `sbx ls --json` lists it, and samples for snapshots and tests.

use serde::{Deserialize, Deserializer};

/// One entry of `sbx ls --json`. Fields Pail doesn't use yet (`id`, `mounts`, timestamps) are
/// ignored, and missing or `null` ones read as empty, so a newer `sbx` adding or dropping fields
/// still lists.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Sandbox {
    pub name: String,
    /// As `sbx` spells it: `running`, `stopped`, ...
    #[serde(default, deserialize_with = "null_as_empty")]
    pub status: String,
    #[serde(default, deserialize_with = "null_as_empty")]
    pub agent: String,
    /// The host folders the agent works on. `sbx create` without a path gives a sandbox none.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub workspaces: Vec<String>,
    /// sbx can't find the workspace folder on the Mac: it was moved, renamed or deleted. `sbx run`
    /// refuses the sandbox, running or not, until the folder is back.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub workspace_missing: bool,
}

/// sbx is written in Go, whose JSON encoder writes a nil list as `null` rather than `[]`.
/// `#[serde(default)]` only covers a missing field, so a `null` would fail the whole listing;
/// this reads it as empty instead.
fn null_as_empty<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(
    d: D,
) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// One per status Pail styles, with a mix of agents. The first name is long enough to overflow
/// the sidebar, one sandbox has two workspaces and one has none.
pub fn samples() -> Vec<Sandbox> {
    let sample = |name: &str, status: &str, agent: &str, workspaces: &[&str]| Sandbox {
        name: name.into(),
        status: status.into(),
        agent: agent.into(),
        workspaces: workspaces.iter().map(|w| (*w).into()).collect(),
        workspace_missing: false,
    };
    vec![
        sample(
            "codex-docker-sandboxes-desktop-manager-experiment",
            "running",
            "codex",
            &["/Users/dev/code/docker-sandboxes-desktop-manager-experiment"],
        ),
        sample("codex-pail", "stopped", "codex", &["/Users/dev/code/pail"]),
        sample(
            "claude-api-server",
            "creating",
            "claude",
            &[
                "/Users/dev/code/api-server",
                "/Users/dev/code/shared-protos",
            ],
        ),
        sample(
            "opencode-website",
            "starting",
            "opencode",
            &["/Users/dev/code/My Website"],
        ),
        sample("codex-docs", "stopping", "codex", &["/Users/dev/code/docs"]),
        sample(
            "copilot-data-pipeline",
            "failed",
            "copilot",
            &["/Users/dev/code/data-pipeline"],
        ),
        sample("shell-scratch", "paused", "shell", &[]),
    ]
}
