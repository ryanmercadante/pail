//! One read-only command over the user's existing OpenSSH configuration.
use super::process;
use crate::sandbox::Sandbox;
use crate::source::SandboxSource;
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, io::Write, path::Path, time::Duration};

const PROTOCOL: u32 = 1;
pub const SBX_FAILED: u8 = 42;
pub const SIGNED_OUT: u8 = 43;
const COMMAND: &str = "~/.local/bin/pail-server inventory";

#[derive(Serialize, Deserialize)]
struct Inventory {
    protocol: u32,
    sandboxes: Vec<Sandbox>,
}

pub fn write_inventory(out: impl Write, sandboxes: Vec<Sandbox>) -> serde_json::Result<()> {
    serde_json::to_writer(
        out,
        &Inventory {
            protocol: PROTOCOL,
            sandboxes,
        },
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Alias,
    Offline,
    HostKey,
    Denied,
    Helper,
    Command,
    Protocol,
    Sbx,
    SignedOut,
}

impl Error {
    pub fn title(self) -> &'static str {
        match self {
            Self::Alias => "Invalid SSH alias",
            Self::Offline => "Offline",
            Self::HostKey => "Check host key",
            Self::Denied => "SSH denied",
            Self::Helper => "Helper missing",
            Self::Command => "Command failed",
            Self::Protocol => "Incompatible reply",
            Self::SignedOut => "Sign in required",
            Self::Sbx => "sbx unavailable",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Self::Alias => "Use a host alias like dev-server from ~/.ssh/config.",
            Self::Offline => "Check the alias, network and SSH service on the remote host.",
            Self::HostKey => "Verify the host key in Terminal before reconnecting.",
            Self::Denied => "Check that your SSH key works without a password prompt.",
            Self::Helper => {
                "Install an executable pail-server at ~/.local/bin/pail-server on the remote host."
            }
            Self::Command => {
                "SSH connected. Run ~/.local/bin/pail-server inventory on the remote host to check the helper."
            }
            Self::Protocol => {
                "Check the helper version, shell output and sandbox IDs on the remote host."
            }
            Self::SignedOut => "Run sbx login on the remote host, then retry.",
            Self::Sbx => "Run sbx version and sbx ls over SSH and check your Docker sign-in.",
        }
    }
}

pub fn valid_alias(alias: &str) -> bool {
    alias.len() <= 253
        && alias
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphanumeric)
        && alias
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

pub struct RemoteHost {
    id: String,
}

impl RemoteHost {
    pub fn new(alias: &str) -> Result<Self, Error> {
        if !valid_alias(alias) {
            return Err(Error::Alias);
        }
        Ok(Self {
            id: format!("ssh:{alias}"),
        })
    }

    pub fn inventory(&self) -> Result<Vec<Sandbox>, Error> {
        self.read(Path::new("/usr/bin/ssh"))
    }

    fn read(&self, ssh: &Path) -> Result<Vec<Sandbox>, Error> {
        let alias = self.id.strip_prefix("ssh:").unwrap();
        // Never interpolate the alias in the remote command, prompt, open tunnels
        // or reuse a connection with different forwarding or host key options.
        let out = process::output(
            ssh,
            &[
                "-T",
                "-n",
                "-oBatchMode=yes",
                "-oStrictHostKeyChecking=yes",
                "-oUpdateHostKeys=no",
                "-oConnectTimeout=8",
                "-oForwardAgent=no",
                "-oForwardX11=no",
                "-oClearAllForwardings=yes",
                "-oControlPath=none",
                "-oPermitLocalCommand=no",
                "-oRemoteCommand=none",
                "--",
                alias,
                COMMAND,
            ],
            Duration::from_secs(40),
        )
        .map_err(|_| Error::Offline)?;
        if !out.status.success() {
            return Err(failure(
                out.status.code(),
                &String::from_utf8_lossy(&out.stderr),
            ));
        }
        decode(&out.stdout)
    }
}

impl SandboxSource for RemoteHost {
    fn id(&self) -> &str {
        &self.id
    }
    fn list(&self) -> Result<Vec<Sandbox>, String> {
        self.inventory().map_err(|e| e.message().into())
    }
}

fn failure(code: Option<i32>, diagnostic: &str) -> Error {
    let message = diagnostic.to_ascii_lowercase();
    match code {
        Some(126 | 127) => Error::Helper,
        Some(n) if n == i32::from(SIGNED_OUT) => Error::SignedOut,
        Some(n) if n == i32::from(SBX_FAILED) => Error::Sbx,
        Some(255) if message.contains("host key") || message.contains("host identification") => {
            Error::HostKey
        }
        Some(255)
            if message.contains("permission denied")
                || message.contains("authentication failed") =>
        {
            Error::Denied
        }
        // OpenSSH reserves 255 for its own errors. Other exit statuses
        // come from the remote command, even if its stderr mentions SSH.
        Some(255) | None => Error::Offline,
        Some(_) => Error::Command,
    }
}

fn decode(bytes: &[u8]) -> Result<Vec<Sandbox>, Error> {
    let inventory: Inventory = serde_json::from_slice(bytes).map_err(|_| Error::Protocol)?;
    let mut ids = HashSet::new();
    if inventory.protocol != PROTOCOL
        || inventory.sandboxes.iter().any(|sb| {
            sb.id.trim().is_empty()
                || sb.name.trim().is_empty()
                || sb.status.trim().is_empty()
                || !ids.insert(&sb.id)
        })
    {
        return Err(Error::Protocol);
    }
    Ok(inventory.sandboxes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_host_aliases() {
        assert_eq!(
            RemoteHost::new("dev-server.local").unwrap().id(),
            "ssh:dev-server.local"
        );
        for alias in [
            "",
            "-V",
            "user@host",
            "mini\n",
            "a b",
            "x;pwd",
            "$(whoami)",
            "mini:22",
        ] {
            assert!(matches!(RemoteHost::new(alias), Err(Error::Alias)));
        }
    }

    #[test]
    fn transport_uses_a_fixed_command_and_rejects_partial_answers() {
        use std::{fs, os::unix::fs::PermissionsExt};
        let dir = std::env::temp_dir().join(format!("pail-ssh-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let script = dir.join("ssh");
        fs::write(
            &script,
            r#"#!/bin/sh
while [ "$1" != -- ] && [ $# -gt 0 ]; do
    case "$1" in
        -oBatchMode=yes) batch=yes ;;
        -oStrictHostKeyChecking=yes) strict=yes ;;
        -oClearAllForwardings=yes) clear=yes ;;
    esac
    shift
done
[ "$batch$strict$clear" = yesyesyes ] && [ $# -eq 3 ] || exit 1
[ "$3" = '~/.local/bin/pail-server inventory' ] || exit 1
echo '{"protocol":1,"sandboxes":[]}'
case "$2" in
    dev-server) exit 0 ;;
    broken) exit 127 ;;
    *) exit 1 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700)).unwrap();
        let success = RemoteHost::new("dev-server").unwrap().read(&script);
        let failure = RemoteHost::new("broken").unwrap().read(&script);
        fs::remove_dir_all(dir).unwrap();
        assert_eq!(success, Ok(vec![]));
        assert_eq!(failure, Err(Error::Helper));
    }

    #[test]
    fn inventory_is_atomic_and_versioned() {
        let sb = Sandbox {
            id: "1".into(),
            name: "api".into(),
            status: "running".into(),
            ..Default::default()
        };
        let mut bytes = vec![];
        write_inventory(&mut bytes, vec![sb.clone()]).unwrap();
        assert_eq!(decode(&bytes).unwrap(), std::slice::from_ref(&sb));
        bytes.clear();
        write_inventory(&mut bytes, vec![sb.clone(), sb]).unwrap();
        assert_eq!(decode(&bytes), Err(Error::Protocol));
        for invalid in [
            r#"{"protocol":2,"sandboxes":[]}"#,
            r#"{"protocol":1,"sandboxes":[{"name":"a","status":"running"}]}"#,
            "noisy login",
        ] {
            assert_eq!(decode(invalid.as_bytes()), Err(Error::Protocol));
        }
    }

    #[test]
    fn diagnoses_failures_without_echoing_output() {
        assert_eq!(
            failure(Some(255), "Host key verification failed."),
            Error::HostKey
        );
        assert_eq!(
            failure(Some(255), "Permission denied (publickey)."),
            Error::Denied
        );
        assert_eq!(failure(Some(255), "Connection refused"), Error::Offline);
        assert_eq!(failure(None, ""), Error::Offline);
        assert_eq!(failure(Some(126), "permission denied"), Error::Helper);
        assert_eq!(failure(Some(127), "not found"), Error::Helper);
        assert_eq!(failure(Some(43), ""), Error::SignedOut);
        for code in [1, 2, 101] {
            assert_eq!(
                failure(Some(code), "Permission denied: private details"),
                Error::Command
            );
        }
        assert_eq!(failure(Some(42), ""), Error::Sbx);
    }
}
