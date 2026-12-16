//! A sandbox as `sbx ls --json` lists it, its ports as `sbx port ls --json` lists them, what
//! `sbx create` is asked to make, and samples for snapshots and tests.

use std::ffi::OsString;
use std::path::PathBuf;

use serde::{Deserialize, Deserializer};

/// One entry of `sbx ls --json`. Fields Pail doesn't use yet (`mounts`, `last_used_at`) are
/// ignored, and missing or `null` ones read as empty, so a newer `sbx` adding or dropping fields
/// still lists.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, serde::Serialize)]
pub struct Sandbox {
    /// Provider ID, unique within its source. Older listings may omit it.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub id: String,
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
    /// When sbx made it, in RFC 3339: `2026-12-12T16:45:19Z`.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub created_at: String,
}

impl Sandbox {
    /// Compare two listings from the same source. A reused name can refer to a new sandbox.
    pub fn same_instance(&self, other: &Self) -> bool {
        self.name == other.name && self.id == other.id && self.created_at == other.created_at
    }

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
    /// `--env-file`, each: files of environment variables sbx reads once, at create, and keeps
    /// with the sandbox. A later file wins over an earlier one.
    pub env_files: Vec<PathBuf>,
}

/// A folder besides the workspace. The agent sees it at the same path as on the Mac.
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub path: PathBuf,
    /// Mounted with `:ro`, so the agent can read it but not change it.
    pub read_only: bool,
}

impl Request {
    /// `sbx create`'s arguments for this sandbox: the name, then `--clone`, `--cpus`, `--memory`
    /// and each `--env-file` when asked for, the agent, the workspace, and each extra folder as
    /// `PATH` or `PATH:ro`. Each is passed on its own, never through a shell. An env file goes by
    /// its path, so its values never appear here.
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
        for file in &self.env_files {
            args.extend(["--env-file".into(), file.clone().into_os_string()]);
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

/// A published port: one entry of `sbx port ls NAME --json`. A sandbox keeps its ports while
/// it's stopped and binds them again when it starts.
#[derive(Clone, Debug, Default, PartialEq, Deserialize)]
pub struct Port {
    /// The Mac address it's bound on: `127.0.0.1` unless it was published otherwise.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub host_ip: String,
    /// The port on the Mac. A port published without one gets one when it's bound, so an inactive
    /// one has none until then.
    #[serde(default)]
    pub host_port: Option<u16>,
    pub sandbox_port: u16,
    /// `tcp4` by default; also `tcp`, `tcp6` and the `udp` ones.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub protocol: String,
    /// Kept but not bound, as every port of a stopped sandbox is.
    #[serde(default, deserialize_with = "null_as_empty")]
    pub inactive: bool,
}

impl Port {
    /// What `sbx port unpublish` takes to remove this one binding and no other:
    /// `127.0.0.1:3000:3000/tcp4`, or `[::1]:3000:3000/tcp` for an IPv6 address. One with no Mac
    /// port yet is only `4000/tcp4`, which removes every binding of that sandbox port: see
    /// [`Port::unpublishes_alone`].
    pub fn spec(&self) -> String {
        let host = match (self.host_ip.as_str(), self.host_port) {
            (_, None) => String::new(),
            ("", Some(port)) => format!("{port}:"),
            (ip, Some(port)) if ip.contains(':') => format!("[{ip}]:{port}:"),
            (ip, Some(port)) => format!("{ip}:{port}:"),
        };
        let protocol = match self.protocol.as_str() {
            "" => String::new(),
            p => format!("/{p}"),
        };
        format!("{host}{}{protocol}", self.sandbox_port)
    }

    /// Whether unpublishing it leaves every other port in `all`, its sandbox's ports. sbx v0.56.0
    /// takes no spec for one without a Mac port, as a stopped sandbox's ephemeral port is, but
    /// its sandbox port alone, which removes all of that sandbox port's bindings.
    pub fn unpublishes_alone(&self, all: &[Port]) -> bool {
        self.host_port.is_some()
            || !all
                .iter()
                .any(|p| p != self && p.sandbox_port == self.sandbox_port)
    }

    /// Where it is on the Mac, as people would type it: `localhost:3000` for loopback.
    pub fn address(&self) -> String {
        let Some(port) = self.host_port else {
            return "A Mac port chosen when it starts".into();
        };
        match self.host_ip.as_str() {
            "" | "127.0.0.1" | "::1" => format!("localhost:{port}"),
            ip if ip.contains(':') => format!("[{ip}]:{port}"),
            ip => format!("{ip}:{port}"),
        }
    }

    /// The page a browser can open on it: TCP, bound, with a Mac port. `localhost` for loopback,
    /// which browsers try on both 127.0.0.1 and ::1.
    pub fn url(&self) -> Option<String> {
        let tcp = self.protocol.is_empty() || self.protocol.starts_with("tcp");
        (tcp && !self.inactive && self.host_port.is_some())
            .then(|| format!("http://{}/", self.address()))
            .map(|url| {
                url.replace("http://0.0.0.0:", "http://localhost:")
                    .replace("http://[::]:", "http://localhost:")
            })
    }
}

/// sbx is written in Go, whose JSON encoder writes a nil list as `null` rather than `[]`.
/// `#[serde(default)]` only covers a missing field, so a `null` would fail the whole listing;
/// this reads it as empty instead.
pub(crate) fn null_as_empty<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(
    d: D,
) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// Ports for a sample: a running one has two published, one at another Mac port; a stopped one
/// keeps one, inactive.
pub fn sample_ports(name: &str) -> Vec<Port> {
    let port = |host: u16, sandbox: u16, inactive: bool| Port {
        host_ip: "127.0.0.1".into(),
        host_port: Some(host),
        sandbox_port: sandbox,
        protocol: "tcp4".into(),
        inactive,
    };
    match name {
        "codex-docker-sandboxes-desktop-manager-experiment" => {
            vec![port(3000, 3000, false), port(8080, 5173, false)]
        }
        "codex-pail" => vec![port(3000, 3000, true)],
        _ => Vec::new(),
    }
}

/// One per status Pail styles, with a mix of agents. The first name is long enough to overflow
/// the sidebar, one sandbox has two workspaces, the second read-only, and one has none.
pub fn samples() -> Vec<Sandbox> {
    let sample = |name: &str, status: &str, agent: &str, workspaces: &[&str]| Sandbox {
        id: String::new(),
        name: name.into(),
        status: status.into(),
        agent: agent.into(),
        workspaces: workspaces.iter().map(|w| (*w).into()).collect(),
        workspace_missing: false,
        created_at: String::new(),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn port(ip: &str, host: Option<u16>, sandbox: u16, protocol: &str) -> Port {
        Port {
            host_ip: ip.into(),
            host_port: host,
            sandbox_port: sandbox,
            protocol: protocol.into(),
            inactive: false,
        }
    }

    /// Each as sbx v0.56 unpublished exactly that binding, leaving the rest.
    #[test]
    fn a_port_unpublishes_only_itself() {
        assert_eq!(
            port("127.0.0.1", Some(3000), 3000, "tcp4").spec(),
            "127.0.0.1:3000:3000/tcp4"
        );
        assert_eq!(
            port("::1", Some(3000), 3000, "tcp").spec(),
            "[::1]:3000:3000/tcp"
        );
        assert_eq!(port("127.0.0.1", None, 4000, "tcp4").spec(), "4000/tcp4");
    }

    /// As sbx v0.56.0 did: `4000/tcp4` removed both a stopped sandbox's ephemeral port and its
    /// 4001→4000, and no spec with an address or port 0 named the ephemeral one alone.
    #[test]
    fn a_port_with_no_mac_port_unpublishes_alone_only_when_its_sandbox_ports_only_binding() {
        let ephemeral = port("127.0.0.1", None, 4000, "tcp4");
        let fixed = port("127.0.0.1", Some(4001), 4000, "tcp4");
        let other = port("127.0.0.1", Some(3000), 3000, "tcp4");
        let all = [ephemeral.clone(), fixed.clone(), other.clone()];
        assert!(!ephemeral.unpublishes_alone(&all));
        assert!(fixed.unpublishes_alone(&all));
        assert!(ephemeral.unpublishes_alone(&[ephemeral.clone(), other]));
    }

    #[test]
    fn a_port_reads_as_where_it_is_on_the_mac() {
        let web = port("127.0.0.1", Some(8080), 3000, "tcp4");
        assert_eq!(web.address(), "localhost:8080");
        assert_eq!(web.url().as_deref(), Some("http://localhost:8080/"));
        assert_eq!(
            port("0.0.0.0", Some(80), 80, "tcp").url().as_deref(),
            Some("http://localhost:80/")
        );
        assert_eq!(
            port("::", Some(80), 80, "tcp6").url().as_deref(),
            Some("http://localhost:80/")
        );
        assert_eq!(
            port("192.168.1.5", Some(80), 80, "tcp4").address(),
            "192.168.1.5:80"
        );
        assert_eq!(port("127.0.0.1", Some(53), 53, "udp4").url(), None);
        let stopped = Port {
            inactive: true,
            ..web
        };
        assert_eq!(stopped.url(), None, "nothing answers until it starts");
        assert_eq!(port("127.0.0.1", None, 4000, "tcp4").url(), None);
    }
}
