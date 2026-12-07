//! A sandbox as Pail shows it, and hardcoded samples until Pail reads them from Docker.

pub struct Sandbox {
    pub name: &'static str,
    /// As `sbx ls --json` spells it: `running`, `stopped`, ...
    pub status: &'static str,
    pub agent: &'static str,
    /// The host folder the agent works on. `sbx create` without a path gives a sandbox none.
    pub workspace: Option<&'static str>,
}

const fn sample(name: &'static str, status: &'static str, agent: &'static str, workspace: Option<&'static str>) -> Sandbox {
    Sandbox { name, status, agent, workspace }
}

/// One per status Pail styles, with a mix of agents. The first name is long enough to overflow
/// the sidebar, and one sandbox has no workspace.
pub const SAMPLES: &[Sandbox] = &[
    sample("codex-docker-sandboxes-desktop-manager-experiment", "running", "codex", Some("/Users/dev/code/docker-sandboxes-desktop-manager-experiment")),
    sample("codex-pail", "stopped", "codex", Some("/Users/dev/code/pail")),
    sample("claude-api-server", "creating", "claude", Some("/Users/dev/code/api-server")),
    sample("opencode-website", "starting", "opencode", Some("/Users/dev/code/My Website")),
    sample("codex-docs", "stopping", "codex", Some("/Users/dev/code/docs")),
    sample("copilot-data-pipeline", "failed", "copilot", Some("/Users/dev/code/data-pipeline")),
    sample("shell-scratch", "paused", "shell", None),
];

pub fn find(name: &str) -> Option<&'static Sandbox> {
    SAMPLES.iter().find(|s| s.name == name)
}
