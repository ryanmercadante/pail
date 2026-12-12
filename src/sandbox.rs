//! A sandbox as `sbx ls --json` lists it, what `sbx create` is asked to make, and samples for
//! snapshots and tests.

use std::ffi::OsString;
use std::path::PathBuf;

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
    /// The host folders the agent works on, the workspace first. `sbx create` without a path gives
    /// a sandbox none. A read-only one is listed as `sbx create` took it, ending in `:ro`; see
    /// [`Sandbox::folders`].
    #[serde(default, deserialize_with = "null_as_empty")]
    pub workspaces: Vec<String>,
    /// sbx can't find the workspace folder on the Mac: it was moved, renamed or deleted. `sbx run`
    /// refuses the sandbox, running or not, until the folder is back.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub workspace_missing: bool,
}

impl Sandbox {
    /// The workspaces as people should read them: `/docs (read-only)` for `/docs:ro`.
    pub fn folders(&self) -> Vec<String> {
        self.workspaces
            .iter()
            .map(|w| match w.strip_suffix(":ro") {
                Some(path) => format!("{path} (read-only)"),
                None => w.clone(),
            })
            .collect()
    }
}

/// A sandbox for `sbx create` to make.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub name: String,
    pub agent: String,
    /// The folder the agent works in.
    pub workspace: PathBuf,
    /// More folders the agent can reach, after the workspace.
    pub folders: Vec<Folder>,
    /// `--clone`: the agent works on a private clone of the workspace's repository, inside the
    /// sandbox, and the workspace itself is mounted read-only.
    pub clone: bool,
    /// `--cpus`. `None` leaves it to sbx, which gives a sandbox all the Mac's CPUs.
    pub cpus: Option<u32>,
    /// `--memory`, in MiB. `None` leaves it to sbx, which gives half the Mac's memory, from 512 MiB
    /// to 32 GiB.
    pub memory_mib: Option<u64>,
}

/// A folder besides the workspace. The agent sees it at the same path as on the Mac.
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub path: PathBuf,
    /// Mounted with `:ro`, so the agent can read it but not change it.
    pub read_only: bool,
}

impl Request {
    /// `sbx create`'s arguments for this sandbox: the name, then `--clone`, `--cpus` and `--memory`
    /// when asked for, the agent, the workspace, and each extra folder as `PATH` or `PATH:ro`. Each
    /// is passed on its own, never through a shell.
    pub fn args(&self) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec!["--name".into(), self.name.clone().into()];
        if self.clone {
            args.push("--clone".into())
        }
        if let Some(cpus) = self.cpus {
            args.extend(["--cpus".into(), cpus.to_string().into()]);
        }
        if let Some(mib) = self.memory_mib {
            // In whole GiB when it is one, as people would write it: 8g, or 1536m.
            let memory = if mib.is_multiple_of(1024) {
                format!("{}g", mib / 1024)
            } else {
                format!("{mib}m")
            };
            args.extend(["--memory".into(), memory.into()]);
        }
        args.push(self.agent.clone().into());
        args.push(self.workspace.clone().into());
        args.extend(self.folders.iter().map(|folder| {
            let mut arg = OsString::from(&folder.path);
            if folder.read_only {
                arg.push(":ro")
            }
            arg
        }));
        args
    }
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
/// the sidebar, one sandbox has two workspaces, the second read-only, and one has none.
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
                "/Users/dev/code/shared-protos:ro",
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
