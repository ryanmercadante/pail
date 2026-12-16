//! Docker's local `sbx` CLI: finding it and running it. Everything here blocks, so the app calls
//! it from a background task.

use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::Duration;

use crate::agent::Service;
use crate::cli::process::{self, last_lines, not_run};
use crate::policy;
use crate::sandbox::{Port, Request, Sandbox};
use zeroize::{Zeroize, Zeroizing};

/// The only supported install on macOS: `brew trust docker/tap`, then `brew install docker/tap/sbx`.
pub const INSTALL_DOCS: &str = "https://docs.docker.com/ai/sandboxes/install/";
pub const INSTALL_COMMANDS: &str = "brew trust docker/tap\nbrew install docker/tap/sbx";

/// Names the `sbx` to use instead of searching for one: a custom install, or a path that doesn't
/// exist to try the missing-CLI screen. Must be absolute.
const OVERRIDE: &str = "PAIL_SBX";

/// How long `sbx` gets to answer before Pail gives up on it and offers Retry.
const TIMEOUT: Duration = Duration::from_secs(15);

/// Creating can download the agent's image first: 37 seconds on a first Codex create here, two
/// once it was cached. This leaves room for a slow network.
const CREATE_TIMEOUT: Duration = Duration::from_secs(600);

/// Stopping a sandbox took under a second here, its open sessions included, and removing a
/// stopped one a third of a second. This leaves room for a busy machine.
const STOP_TIMEOUT: Duration = Duration::from_secs(60);

// Finder and noninteractive SSH sessions can have a minimal PATH.
// Check standard system installs on Linux and Homebrew on macOS.
#[cfg(target_os = "linux")]
const FALLBACK_BINS: &[&str] = &["/usr/local/bin", "/usr/bin"];
#[cfg(not(target_os = "linux"))]
const FALLBACK_BINS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin"];

/// What Pail knows about the CLI.
#[derive(Clone, Debug, PartialEq)]
pub enum Cli {
    Checking,
    /// `sbx version` answered.
    Ready {
        path: PathBuf,
        version: String,
    },
    /// No `sbx` on `PATH`, in the standard install locations, or at `PAIL_SBX`.
    Missing,
    /// Found, but `sbx version` failed or answered with something Pail doesn't understand.
    Failed {
        message: String,
    },
}

/// Finds `sbx` and asks it for its version.
pub fn check() -> Cli {
    check_with(
        std::env::var_os(OVERRIDE),
        std::env::var_os("PATH").as_deref(),
        FALLBACK_BINS,
        TIMEOUT,
    )
}

/// [`check`] with the environment and the fallback folders passed in.
fn check_with(
    over: Option<OsString>,
    path: Option<&OsStr>,
    extra: &[&str],
    timeout: Duration,
) -> Cli {
    let found = match over.map(PathBuf::from) {
        // A bare name would be checked in the working folder but run from `PATH`.
        Some(p) if !p.is_absolute() => {
            return Cli::Failed {
                message: format!(
                    "{OVERRIDE} must be an absolute path, not \"{}\".",
                    p.display()
                ),
            };
        }
        Some(p) => Some(p).filter(|p| is_executable(p)),
        None => find(path, extra),
    };
    match found {
        Some(sbx) => version(sbx, timeout),
        None => Cli::Missing,
    }
}

/// The first executable `sbx` in `path`'s folders, then in `extra`. Relative folders in `path`
/// are skipped: they'd resolve against wherever Pail happened to start.
fn find(path: Option<&OsStr>, extra: &[&str]) -> Option<PathBuf> {
    let dirs = path
        .into_iter()
        .flat_map(std::env::split_paths)
        .filter(|d| d.is_absolute());
    dirs.chain(extra.iter().map(PathBuf::from))
        .map(|d| d.join("sbx"))
        .find(|p| is_executable(p))
}

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn version(path: PathBuf, timeout: Duration) -> Cli {
    let out = match run(&path, &["version", "--json"], timeout) {
        Ok(out) if out.status.success() => out,
        Ok(out) => {
            return Cli::Failed {
                message: failure(&out),
            };
        }
        Err(e) => {
            return Cli::Failed {
                message: not_run(&path, e),
            };
        }
    };
    match parse_version(&out.stdout) {
        Some(version) => Cli::Ready { path, version },
        None => Cli::Failed {
            message: not_understood("sbx version --json", &out.stdout, None),
        },
    }
}

/// Every sandbox `sbx` knows, in the order it lists them; empty when there are none.
pub fn list(sbx: &Path) -> Result<Vec<Sandbox>, String> {
    let out = match run(sbx, &["ls", "--json"], TIMEOUT) {
        Ok(out) if out.status.success() => out,
        Ok(out) => return Err(failure(&out)),
        Err(e) => return Err(not_run(sbx, e)),
    };
    parse_list(&out.stdout).map_err(|e| not_understood("sbx ls --json", &out.stdout, Some(e)))
}

/// A bare JSON array (since `sbx` v0.48.0). Docker doesn't say what an empty inventory prints, so
/// `[]`, `null` and no output at all each read as none.
fn parse_list(json: &[u8]) -> serde_json::Result<Vec<Sandbox>> {
    if json.trim_ascii().is_empty() {
        return Ok(Vec::new());
    }
    Ok(serde_json::from_slice::<Option<Vec<Sandbox>>>(json)?.unwrap_or_default())
}

/// Cloud access is explicit on every call. Never retry this as a local listing.
pub(crate) fn list_cloud(sbx: &Path) -> Result<Vec<Sandbox>, String> {
    let out = run(sbx, &["--cloud", "ls", "--json"], TIMEOUT).map_err(|e| not_run(sbx, e))?;
    if !out.status.success() {
        // Cloud errors can include account details and server response bodies.
        let why = failure(&out).to_ascii_lowercase();
        let message = if why.contains("subscription") {
            "Cloud access requires a Docker Agentic Platform subscription. Run sbx login with a subscribed account."
        } else if [
            "not signed in",
            "unauthorized",
            "unauthenticated",
            "sbx login",
            "not logged in",
        ]
        .iter()
        .any(|s| why.contains(s))
        {
            "Sign in to Docker with sbx login in Terminal, then retry."
        } else if why.contains("unknown flag") && why.contains("--cloud") {
            "Update Docker Sandboxes to a version that supports --cloud."
        } else {
            "Docker Cloud is unavailable. Check your connection or run sbx --cloud ls in Terminal."
        };
        return Err(message.into());
    }
    parse_cloud_list(&out.stdout).map_err(|()| {
        "Pail couldn't read the Docker Cloud list. Check sbx --cloud ls --json in Terminal.".into()
    })
}

/// Read just the cloud summary. A remote workspace is never a path on this Mac.
/// Reject a partial or ambiguous list rather than reporting it as an empty account.
fn parse_cloud_list(json: &[u8]) -> Result<Vec<Sandbox>, ()> {
    #[derive(serde::Deserialize)]
    struct Summary {
        id: String,
        name: Option<String>,
        status: String,
        agent: Option<String>,
        created_at: Option<String>,
    }
    if json.trim_ascii().is_empty() {
        return Ok(Vec::new());
    }
    let rows = serde_json::from_slice::<Option<Vec<Summary>>>(json)
        .map_err(|_| ())?
        .unwrap_or_default();
    let mut ids = std::collections::BTreeSet::new();
    rows.into_iter()
        .map(|row| {
            if row.id.trim().is_empty()
                || row.status.trim().is_empty()
                || !ids.insert(row.id.clone())
            {
                return Err(());
            }
            Ok(Sandbox {
                name: row
                    .name
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(|| row.id.clone()),
                id: row.id,
                status: row.status,
                agent: row.agent.unwrap_or_default(),
                created_at: row.created_at.unwrap_or_default(),
                ..Sandbox::default()
            })
        })
        .collect()
}

/// Creates the sandbox `request` describes: its agent on its workspace, with any extra folders.
pub fn create(sbx: &Path, request: &Request) -> Result<(), String> {
    create_with(sbx, request, CREATE_TIMEOUT)
}

fn create_with(sbx: &Path, request: &Request, timeout: Duration) -> Result<(), String> {
    let args: Vec<OsString> = ["create".into(), "--no-progress".into()]
        .into_iter()
        .chain(request.args())
        .collect();
    match run(sbx, &args, timeout) {
        Ok(out) if out.status.success() => Ok(()),
        Ok(mut out) if !request.env_files.is_empty() => {
            // Whatever sbx printed is wiped unread: it can repeat a line of an env file, and
            // there's no telling every way it might, so none of it is shown.
            let said = if mentions_env_file(&out) {
                ENV_FILE_REFUSED.into()
            } else {
                format!("{CREATE_FAILED_WITH_ENV} ({})", out.status)
            };
            out.stdout.zeroize();
            out.stderr.zeroize();
            Err(said)
        }
        Ok(out) => Err(from_the_error(failure(&out))),
        Err(e) => Err(not_run(sbx, e)),
    }
}

/// What a create sbx refused for an env file says, in place of what sbx printed, which can repeat
/// a line of the file, and with it a secret. Pail checks the files first, so this is rare.
const ENV_FILE_REFUSED: &str =
    "sbx couldn't read an env file. Check that each line is NAME=value, then try again.";

/// What any other create sbx refused with env files says, in place of what sbx printed.
const CREATE_FAILED_WITH_ENV: &str = "sbx didn't create the sandbox. With env files, Pail doesn't show what sbx said, since it can repeat a line of one.";

/// Whether sbx's output is about an env file: `error: read env-file: ...`, as v0.56.0 says it.
/// Searched as bytes, so no copy of it is left behind to wipe.
fn mentions_env_file(out: &Output) -> bool {
    [&out.stdout, &out.stderr].iter().any(|said| {
        said.windows(8)
            .any(|w| w == b"env-file" || w == b"env file")
    })
}

/// Stops the sandbox named `name`, ending any session open in it; `sbx run` starts it again. A
/// sandbox that's already stopped stops again without complaint.
pub fn stop(sbx: &Path, name: &str) -> Result<(), String> {
    stop_with(sbx, name, STOP_TIMEOUT)
}

fn stop_with(sbx: &Path, name: &str, timeout: Duration) -> Result<(), String> {
    // `--` so a name can't be read as a flag.
    match run(sbx, &["stop", "--", name], timeout) {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => Err(from_the_error(failure(&out))),
        Err(e) => Err(not_run(sbx, e)),
    }
}

/// Removes the sandbox named `name`: its container, its state and what's kept only inside it.
/// The workspace folders on the Mac stay. `--force` because `--no-input` refuses to ask, and it
/// takes one named sandbox, never `--all`.
pub fn remove(sbx: &Path, name: &str) -> Result<(), String> {
    remove_with(sbx, name, STOP_TIMEOUT)
}

fn remove_with(sbx: &Path, name: &str, timeout: Duration) -> Result<(), String> {
    match run(sbx, &["rm", "--force", "--", name], timeout) {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => Err(from_the_error(failure(&out))),
        Err(e) => Err(not_run(sbx, e)),
    }
}

/// The ports published from the sandbox named `name`, bound or not.
/// What the sandbox named `name` asked for over the network, allowed and blocked, as sbx's proxy
/// logged it: every host, since sbx keeps one entry per host.
pub fn policy_log(sbx: &Path, name: &str) -> Result<policy::Log, String> {
    policy_log_with(sbx, name, TIMEOUT)
}

fn policy_log_with(sbx: &Path, name: &str, timeout: Duration) -> Result<policy::Log, String> {
    let args = ["policy", "log", "--json", "--limit", "0", "--", name];
    let out = match run(sbx, &args, timeout) {
        Ok(out) if out.status.success() => out,
        Ok(out) => return Err(from_the_error(failure(&out))),
        Err(e) => return Err(not_run(sbx, e)),
    };
    serde_json::from_slice(&out.stdout)
        .map_err(|e| not_understood("sbx policy log --json", &out.stdout, Some(e)))
}

/// Where `target`, `example.com:443`, stands now for the sandbox named `name`: allowed, refused by
/// no rule allowing it, or by a deny rule. Read-only. sbx exits 1 for one it would refuse.
pub fn policy_check(sbx: &Path, name: &str, target: &str) -> Result<policy::Check, String> {
    policy_check_with(sbx, name, target, TIMEOUT)
}

fn policy_check_with(
    sbx: &Path,
    name: &str,
    target: &str,
    timeout: Duration,
) -> Result<policy::Check, String> {
    let args = [
        "policy",
        "check",
        "network",
        "--sandbox",
        name,
        "--json",
        "--",
        target,
    ];
    // sbx v0.56.0 exits 1 for a host it would refuse, with the answer on stdout all the same.
    let out = run(sbx, &args, timeout).map_err(|e| not_run(sbx, e))?;
    match serde_json::from_slice(&out.stdout) {
        Ok(check) => Ok(check),
        Err(_) if !out.status.success() => Err(from_the_error(failure(&out))),
        Err(e) => Err(not_understood(
            "sbx policy check --json",
            &out.stdout,
            Some(e),
        )),
    }
}

/// Adds a rule allowing `target`, as logged, `example.com:443`, for the sandbox named `name` or
/// for every sandbox. Only a host spelled literally, never a pattern: see [`policy::allowable`].
/// A host already allowed in that scope stays as it is: sbx says it's already covered.
pub fn allow_host(
    sbx: &Path,
    name: &str,
    target: &str,
    scope: policy::Scope,
) -> Result<(), String> {
    allow_host_with(sbx, name, target, scope, TIMEOUT)
}

fn allow_host_with(
    sbx: &Path,
    name: &str,
    target: &str,
    scope: policy::Scope,
    timeout: Duration,
) -> Result<(), String> {
    if !policy::allowable(target) {
        return Err(format!(
            "Pail only allows a host by name or address, not {target}."
        ));
    }
    let mut args = vec!["policy", "allow", "network"];
    if scope == policy::Scope::Sandbox {
        args.extend(["--sandbox", name]);
    }
    args.extend(["--", target]);
    match run(sbx, &args, timeout) {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => Err(from_the_error(failure(&out))),
        Err(e) => Err(not_run(sbx, e)),
    }
}

pub fn ports(sbx: &Path, name: &str) -> Result<Vec<Port>, String> {
    ports_with(sbx, name, TIMEOUT)
}

fn ports_with(sbx: &Path, name: &str, timeout: Duration) -> Result<Vec<Port>, String> {
    // Flags before `--`, which sbx wants, so a name can't be read as a flag.
    let out = match run(sbx, &["port", "ls", "--json", "--", name], timeout) {
        Ok(out) if out.status.success() => out,
        Ok(out) => return Err(from_the_error(failure(&out))),
        Err(e) => return Err(not_run(sbx, e)),
    };
    if out.stdout.trim_ascii().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_slice::<Option<Vec<Port>>>(&out.stdout)
        .map(Option::unwrap_or_default)
        .map_err(|e| not_understood("sbx port ls --json", &out.stdout, Some(e)))
}

/// Publishes a port of the sandbox named `name` on the Mac, as `spec` says:
/// `[[HOST_IP:]HOST_PORT:]SANDBOX_PORT[/PROTOCOL]`. A stopped sandbox starts for it, so Pail only
/// asks for a running one.
pub fn publish(sbx: &Path, name: &str, spec: &str) -> Result<(), String> {
    port_change(sbx, "publish", name, spec, STOP_TIMEOUT)
}

/// Unpublishes that one binding, leaving any others of the same sandbox port. A stopped sandbox
/// stays stopped.
pub fn unpublish(sbx: &Path, name: &str, port: &Port) -> Result<(), String> {
    port_change(sbx, "unpublish", name, &port.spec(), STOP_TIMEOUT)
}

fn port_change(
    sbx: &Path,
    verb: &str,
    name: &str,
    spec: &str,
    timeout: Duration,
) -> Result<(), String> {
    match run(sbx, &["port", verb, "--json", "--", name, spec], timeout) {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => Err(from_the_error(failure(&out))),
        Err(e) => Err(not_run(sbx, e)),
    }
}

/// `sbx` prints what it's resolving, and warnings, before an error. Starts at the error when
/// there is one.
fn from_the_error(message: String) -> String {
    let lines: Vec<&str> = message.lines().collect();
    match lines.iter().position(|line| line.starts_with("error:")) {
        Some(at) if at > 0 => lines[at..].join("\n"),
        _ => message,
    }
}

/// How each service's account is stored for every sandbox, for the services Pail shows: `oauth`
/// for a sign-in, otherwise sbx's name for its kind (`service` for an API key). A service with no
/// account isn't there.
pub type Accounts = BTreeMap<Service, String>;

/// The accounts every sandbox's agents sign in with. sbx lists a key and a sign-in both as
/// `service`; only its stand-in for the secret, `(oauth configured)`, tells them apart.
pub fn accounts(sbx: &Path) -> Result<Accounts, String> {
    accounts_with(sbx, TIMEOUT)
}

fn accounts_with(sbx: &Path, timeout: Duration) -> Result<Accounts, String> {
    #[derive(serde::Deserialize)]
    struct Listed {
        #[serde(default)]
        secrets: Vec<Secret>,
    }
    #[derive(serde::Deserialize)]
    struct Secret {
        #[serde(default)]
        name: String,
        #[serde(rename = "type", default)]
        kind: String,
        #[serde(default)]
        secret: String,
    }
    let out = match run(sbx, &["secret", "ls", "--global", "--json"], timeout) {
        Ok(out) if out.status.success() => out,
        Ok(out) => return Err(failure(&out)),
        Err(e) => return Err(not_run(sbx, e)),
    };
    let listed: Listed = serde_json::from_slice(&out.stdout)
        .map_err(|e| not_understood("sbx secret ls --json", &out.stdout, Some(e)))?;
    Ok(listed
        .secrets
        .into_iter()
        .filter_map(|s| {
            let service = Service::from_id(&s.name)?;
            let kind = if s.secret.to_ascii_lowercase().contains("oauth") {
                "oauth".into()
            } else {
                s.kind
            };
            Some((service, kind))
        })
        .collect())
}

/// Saves `key` as `service`'s API key for every sandbox, replacing any account already there. The
/// key goes to sbx on its standard input, never among its arguments, and its copy is wiped once
/// written.
pub fn save_key(sbx: &Path, service: Service, key: &str) -> Result<(), String> {
    save_key_with(sbx, service, key, TIMEOUT)
}

/// What a failed save says, in place of what sbx printed, which could repeat the key.
fn key_not_saved(service: Service) -> String {
    format!(
        "sbx didn't save the key. Check that it's an {} API key, then try again.",
        service.label()
    )
}

fn save_key_with(sbx: &Path, service: Service, key: &str, timeout: Duration) -> Result<(), String> {
    let args: [&OsStr; 5] = [
        "--no-input".as_ref(),
        "secret".as_ref(),
        "set".as_ref(),
        service.id().as_ref(),
        "--force".as_ref(),
    ];
    match process::output_with(
        sbx,
        &args,
        Some(Zeroizing::new(key.as_bytes().to_vec())),
        timeout,
    ) {
        Ok(mut out) => {
            // Whatever sbx printed is wiped unread.
            out.stdout.zeroize();
            out.stderr.zeroize();
            if out.status.success() {
                Ok(())
            } else {
                Err(format!("{} ({})", key_not_saved(service), out.status))
            }
        }
        Err(e) => Err(not_run(sbx, e)),
    }
}

/// Removes `service`'s account every sandbox uses, API key or sign-in.
pub fn remove_account(sbx: &Path, service: Service) -> Result<(), String> {
    match run(sbx, &["secret", "rm", service.id(), "--force"], TIMEOUT) {
        Ok(out) if out.status.success() => Ok(()),
        Ok(out) => Err(failure(&out)),
        Err(e) => Err(not_run(sbx, e)),
    }
}

fn not_understood(command: &str, stdout: &[u8], why: Option<serde_json::Error>) -> String {
    let why = why.map(|e| format!(" ({e})")).unwrap_or_default();
    last_lines(format!(
        "`{command}` printed something Pail doesn't understand{why}:\n{}",
        String::from_utf8_lossy(stdout).trim()
    ))
}

/// Runs `sbx` through [`process::output`], with `--no-input` so a command that would prompt fails
/// instead.
fn run<A: AsRef<OsStr>>(sbx: &Path, args: &[A], timeout: Duration) -> io::Result<Output> {
    let args: Vec<&OsStr> = std::iter::once("--no-input".as_ref())
        .chain(args.iter().map(AsRef::as_ref))
        .collect();
    process::output(sbx, &args, timeout)
}

fn failure(out: &Output) -> String {
    process::failure(Path::new("sbx"), out)
}

/// `{"client": {"version": "v0.55.0", ...}, "server": {...}}` gives `v0.55.0`.
fn parse_version(json: &[u8]) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Version {
        client: Client,
    }
    #[derive(serde::Deserialize)]
    struct Client {
        version: String,
    }
    serde_json::from_slice::<Version>(json)
        .ok()
        .map(|v| v.client.version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::process::FAILURE_LINES;
    use crate::sandbox::Folder;
    use crate::source::{DockerCloud, Inventory, Listing, Local, SandboxSource};
    use std::ffi::OsString;
    use std::time::Instant;

    /// A fresh folder whose name has a space in it, removed when dropped.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Dir {
            let dir = std::env::temp_dir().join(format!("pail test {}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Dir(dir)
        }

        /// Writes `name` into a subfolder, executable when `mode` says so.
        fn file(&self, sub: &str, name: &str, body: &str, mode: u32) -> PathBuf {
            let dir = self.0.join(sub);
            std::fs::create_dir_all(&dir).unwrap();
            let path = dir.join(name);
            std::fs::write(&path, body).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
            path
        }

        fn sub(&self, sub: &str) -> String {
            self.0.join(sub).to_str().unwrap().to_owned()
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn joined(dirs: &[&str]) -> OsString {
        std::env::join_paths(dirs).unwrap()
    }

    #[test]
    fn finds_sbx_on_path_before_homebrew() {
        let d = Dir::new("path-first");
        let on_path = d.file("path", "sbx", "", 0o755);
        d.file("brew", "sbx", "", 0o755);
        assert_eq!(
            find(Some(&joined(&[&d.sub("path")])), &[&d.sub("brew")]),
            Some(on_path)
        );
    }

    #[test]
    fn falls_back_to_homebrew_with_launchds_path() {
        let d = Dir::new("fallback");
        let brew = d.file("brew", "sbx", "", 0o755);
        assert_eq!(
            find(
                Some(OsStr::new("/usr/bin:/bin:/usr/sbin:/sbin")),
                &[&d.sub("brew")]
            ),
            Some(brew.clone())
        );
        assert_eq!(find(None, &[&d.sub("brew")]), Some(brew));
    }

    #[test]
    fn skips_files_that_cant_run_and_folders_named_sbx() {
        let d = Dir::new("skips");
        d.file("plain", "sbx", "", 0o644);
        std::fs::create_dir_all(d.0.join("folder/sbx")).unwrap();
        assert_eq!(
            find(Some(&joined(&[&d.sub("plain"), &d.sub("folder")])), &[]),
            None
        );
    }

    #[test]
    fn skips_relative_folders_even_when_they_hold_an_sbx() {
        let d = Dir::new("relative");
        d.file("rel", "sbx", "", 0o755);
        // The same folder, spelled relative to the working folder.
        let cwd = std::env::current_dir().unwrap();
        let up = "../".repeat(cwd.components().count() - 1);
        let relative = format!("{up}{}", d.sub("rel").trim_start_matches('/'));
        assert!(
            is_executable(&Path::new(&relative).join("sbx")),
            "the relative folder does hold an sbx"
        );
        assert_eq!(find(Some(&joined(&[&relative])), &[]), None);
    }

    #[test]
    fn reads_the_version_from_a_cli_at_a_path_with_spaces() {
        let d = Dir::new("version");
        // Fails unless the arguments arrive separately and unchanged.
        let sbx = d.file("bin dir", "sbx", "#!/bin/sh\n[ \"$1\" = --no-input ] && [ \"$2\" = version ] && [ \"$3\" = --json ] && [ $# -eq 3 ] || exit 3\necho '{\"client\":{\"version\":\"v9.9.9\"},\"server\":{\"state\":\"running\"}}'\n", 0o755);
        assert_eq!(
            version(sbx.clone(), TIMEOUT),
            Cli::Ready {
                path: sbx,
                version: "v9.9.9".into()
            }
        );
    }

    #[test]
    fn a_failing_cli_reports_what_it_said() {
        let d = Dir::new("fails");
        let sbx = d.file(
            "bin",
            "sbx",
            "#!/bin/sh\necho 'daemon not running' >&2\nexit 1\n",
            0o755,
        );
        assert_eq!(
            version(sbx, TIMEOUT),
            Cli::Failed {
                message: "daemon not running".into()
            }
        );
        let quiet = d.file("quiet", "sbx", "#!/bin/sh\nexit 2\n", 0o755);
        assert_eq!(
            version(quiet, TIMEOUT),
            Cli::Failed {
                message: "sbx exit status: 2".into()
            }
        );
    }

    #[test]
    fn unexpected_output_fails_with_what_was_printed() {
        let d = Dir::new("garbled");
        let sbx = d.file("bin", "sbx", "#!/bin/sh\necho 'sbx version v1'\n", 0o755);
        let Cli::Failed { message } = version(sbx, TIMEOUT) else {
            panic!("expected a failure")
        };
        assert!(message.ends_with("sbx version v1"), "{message}");
    }

    #[test]
    fn a_long_failure_keeps_only_its_last_lines() {
        let d = Dir::new("long");
        let sbx = d.file(
            "bin",
            "sbx",
            "#!/bin/sh\nfor i in $(seq 1 40); do echo \"line $i\" >&2; done\nexit 1\n",
            0o755,
        );
        let Cli::Failed { message } = version(sbx, TIMEOUT) else {
            panic!("expected a failure")
        };
        let lines: Vec<&str> = message.lines().collect();
        assert_eq!(lines.len(), FAILURE_LINES + 1, "{message}");
        assert_eq!(
            (lines[0], lines[1], lines[FAILURE_LINES]),
            ("…", "line 29", "line 40")
        );
    }

    #[test]
    fn a_cli_that_doesnt_answer_is_given_up_on() {
        let d = Dir::new("hangs");
        // The `sleep` outlives the killed shell and keeps the output pipes open.
        let sbx = d.file("bin", "sbx", "#!/bin/sh\nsleep 30\n", 0o755);
        let start = Instant::now();
        let got = version(sbx, Duration::from_millis(300));
        assert!(
            start.elapsed() < Duration::from_secs(3),
            "took {:?}",
            start.elapsed()
        );
        assert_eq!(
            got,
            Cli::Failed {
                message: "sbx version didn't finish within 0.3 seconds.".into()
            }
        );
    }

    #[test]
    fn pail_sbx_wins_over_path_and_must_be_absolute() {
        let d = Dir::new("override");
        let answers =
            |v: &str| format!("#!/bin/sh\necho '{{\"client\":{{\"version\":\"{v}\"}}}}'\n");
        let chosen = d.file("chosen", "sbx", &answers("v1-chosen"), 0o755);
        d.file("path", "sbx", &answers("v1-path"), 0o755);
        let path = joined(&[&d.sub("path")]);
        let check =
            |over: Option<&str>| check_with(over.map(OsString::from), Some(&path), &[], TIMEOUT);

        assert_eq!(
            check(Some(chosen.to_str().unwrap())),
            Cli::Ready {
                path: chosen.clone(),
                version: "v1-chosen".into()
            }
        );
        assert_eq!(
            check(None),
            Cli::Ready {
                path: d.0.join("path/sbx"),
                version: "v1-path".into()
            }
        );
        assert_eq!(
            check(Some(&d.sub("nowhere/sbx"))),
            Cli::Missing,
            "an override that isn't there doesn't fall back to PATH"
        );
        let Cli::Failed { message } = check(Some("sbx")) else {
            panic!("a bare name is refused")
        };
        assert!(message.contains("absolute"), "{message}");
    }

    #[test]
    fn parses_the_installed_clis_version_output() {
        let json = br#"{"client":{"version":"v0.55.0","revision":"4e3a","build_id":"1"},"server":{"state":"running","version":"v0.55.0","api_version":"0.58.0"}}"#;
        assert_eq!(parse_version(json).as_deref(), Some("v0.55.0"));
        assert_eq!(parse_version(b"{}"), None);
    }

    /// `sbx ls --json` from v0.55.0, with one sandbox.
    const LS_ONE: &str = r#"[
  {
    "name": "opencode-learn-ai-coding-starter",
    "id": "f192992b-6e59-45bf-a879-a9c8b3dd71c5",
    "agent": "opencode",
    "status": "stopped",
    "last_used_at": "2026-12-07T02:51:06.769424Z",
    "mounts": [
      "/Users/dev/learn-ai-coding-starter:/Users/dev/learn-ai-coding-starter",
      "/Users/dev/Library/Application Support/com.docker.sandboxes/sandboxes/agent-skills:/home/agent/.config/opencode/skills:ro"
    ],
    "workspaces": ["/Users/dev/learn-ai-coding-starter"],
    "created_at": "2026-12-07T02:49:28Z"
  }
]"#;

    #[test]
    fn reads_a_sandboxs_policy_log_through_the_cli() {
        let d = Dir::new("policy-log");
        let script = "#!/bin/sh\n[ \"$*\" = '--no-input policy log --json --limit 0 -- my-box' ] || exit 3\necho '{\"allowed\": [], \"blocked\": [{\"sandbox_id\": \"my-box\", \"host\": \"example.com:443\", \"reason\": \"No matching allow rule (default deny)\", \"count\": 2, \"last_seen\": \"2026-12-12T11:45:21.6-05:00\"}]}'\n";
        let sbx = d.file("bin", "sbx", script, 0o755);
        let log = policy_log_with(&sbx, "my-box", TIMEOUT).unwrap();
        assert_eq!(log.blocked.len(), 1);
        assert_eq!(log.blocked[0].host, "example.com:443");
        assert_eq!(log.blocked[0].count, 2);
        let refused = d.file(
            "refused",
            "sbx",
            "#!/bin/sh\necho 'error: sandboxd is not running' >&2\nexit 1\n",
            0o755,
        );
        assert_eq!(
            policy_log_with(&refused, "my-box", TIMEOUT),
            Err("error: sandboxd is not running".into())
        );
    }

    #[test]
    fn checks_a_host_and_allows_it_for_a_sandbox_or_every_one() {
        let d = Dir::new("policy-allow");
        let check = "#!/bin/sh\n[ \"$*\" = '--no-input policy check network --sandbox my-box --json -- example.com:443' ] || exit 3\necho '{\"allowed\": false, \"deny_kind\": \"implicit\"}'\nexit 1\n";
        let sbx = d.file("check", "sbx", check, 0o755);
        assert_eq!(
            policy_check_with(&sbx, "my-box", "example.com:443", TIMEOUT)
                .unwrap()
                .standing(),
            policy::Standing::Refused
        );

        let down = d.file(
            "down",
            "sbx",
            "#!/bin/sh\necho 'error: sandboxd is not running' >&2\nexit 1\n",
            0o755,
        );
        assert_eq!(
            policy_check_with(&down, "my-box", "example.com:443", TIMEOUT),
            Err("error: sandboxd is not running".into())
        );

        let mine = "#!/bin/sh\n[ \"$*\" = '--no-input policy allow network --sandbox my-box -- example.com:443' ] || exit 3\necho 'Added rule 2b854de4 to policy local (scope: sandbox:my-box): example.com:443 [tcp]'\n";
        let sbx = d.file("mine", "sbx", mine, 0o755);
        let allow =
            |sbx: &Path, target, scope| allow_host_with(sbx, "my-box", target, scope, TIMEOUT);
        assert_eq!(
            allow(&sbx, "example.com:443", policy::Scope::Sandbox),
            Ok(())
        );
        let every = "#!/bin/sh\n[ \"$*\" = '--no-input policy allow network -- example.com:443' ] || exit 3\n";
        let sbx = d.file("every", "sbx", every, 0o755);
        assert_eq!(allow(&sbx, "example.com:443", policy::Scope::Every), Ok(()));

        // A pattern logged from inside the sandbox never reaches sbx.
        let never = d.file("never", "sbx", "#!/bin/sh\nexit 7\n", 0o755);
        assert_eq!(
            allow(&never, "**:443", policy::Scope::Every),
            Err("Pail only allows a host by name or address, not **:443.".into())
        );
    }

    #[test]
    fn parses_the_installed_clis_list() {
        let want = Sandbox {
            id: "f192992b-6e59-45bf-a879-a9c8b3dd71c5".into(),
            name: "opencode-learn-ai-coding-starter".into(),
            status: "stopped".into(),
            agent: "opencode".into(),
            workspaces: vec!["/Users/dev/learn-ai-coding-starter".into()],
            workspace_missing: false,
            created_at: "2026-12-07T02:49:28Z".into(),
        };
        assert_eq!(parse_list(LS_ONE.as_bytes()).unwrap(), vec![want]);
    }

    /// v0.55.0 lists a sandbox whose workspace folder was moved away with these two flags, running
    /// or stopped, and drops them once the folder is back.
    #[test]
    fn reads_a_moved_workspace() {
        let listed = br#"[{"name":"pail-probe","id":"f2a7ab6e-59cd-48bb-a931-4da1184f2b7e","agent":"codex","status":"stopped","last_used_at":"2026-12-10T13:23:36.174191Z","mounts":["/Users/dev/move probe/ws:/Users/dev/move probe/ws"],"workspaces":["/Users/dev/move probe/ws"],"created_at":"2026-12-10T13:23:33Z","mount_missing":true,"workspace_missing":true}]"#;
        let got = parse_list(listed).unwrap();
        assert!(got[0].workspace_missing);
        assert_eq!(got[0].workspaces, ["/Users/dev/move probe/ws"]);
    }

    /// v0.56.0 lists a read-only extra folder among the workspaces with its `:ro`.
    #[test]
    fn reads_a_read_only_folder() {
        let listed = br#"[{"name":"pail-check-folders","id":"850b7edd-48d5-44f9-ad31-ca87faa300a0","agent":"shell","status":"running","last_used_at":"2026-12-12T02:54:07.685806Z","mounts":["/Users/dev/ws:/Users/dev/ws","/Users/dev/ro docs:/Users/dev/ro docs:ro","/Users/dev/rw:/Users/dev/rw"],"workspaces":["/Users/dev/ws","/Users/dev/ro docs:ro","/Users/dev/rw"],"created_at":"2026-12-12T02:54:01Z"}]"#;
        let got = parse_list(listed).unwrap();
        assert_eq!(
            got[0].folders(),
            [
                "/Users/dev/ws",
                "/Users/dev/ro docs (read-only)",
                "/Users/dev/rw"
            ]
        );
    }

    #[test]
    fn an_empty_list_reads_as_none_however_its_printed() {
        for empty in ["[]", "null", "", "  \n"] {
            assert_eq!(parse_list(empty.as_bytes()).unwrap(), vec![], "{empty:?}");
        }
    }

    #[test]
    fn missing_or_null_fields_read_as_empty_and_unknown_ones_are_ignored() {
        let got = parse_list(
            br#"[{"name":"a","id":null,"workspaces":null,"agent":null,"detached":true,"ports":[8080]}]"#,
        )
        .unwrap();
        assert_eq!(
            got,
            vec![Sandbox {
                name: "a".into(),
                ..Sandbox::default()
            }]
        );
    }

    #[test]
    fn a_list_pail_cant_read_is_an_error() {
        assert!(
            parse_list(br#"{"sandboxes":[]}"#).is_err(),
            "the pre-0.48 shape"
        );
        assert!(
            parse_list(br#"[{"status":"running"}]"#).is_err(),
            "a sandbox without a name"
        );
    }

    #[test]
    fn lists_through_the_cli() {
        let d = Dir::new("ls");
        let script = format!(
            "#!/bin/sh\n[ \"$1\" = --no-input ] && [ \"$2\" = ls ] && [ \"$3\" = --json ] && [ $# -eq 3 ] || exit 3\ncat <<'EOF'\n{LS_ONE}\nEOF\n"
        );
        let sbx = d.file("bin dir", "sbx", &script, 0o755);
        assert_eq!(
            Local { sbx: &sbx }.list().unwrap(),
            parse_list(LS_ONE.as_bytes()).unwrap()
        );

        let broken = d.file(
            "broken",
            "sbx",
            "#!/bin/sh\necho 'You are not signed in. Run: sbx login' >&2\nexit 1\n",
            0o755,
        );
        assert_eq!(
            Local { sbx: &broken }.list(),
            Err("You are not signed in. Run: sbx login".into())
        );
        let garbled = d.file("garbled", "sbx", "#!/bin/sh\necho 'NAME  STATUS'\n", 0o755);
        let message = Local { sbx: &garbled }.list().unwrap_err();
        assert!(
            message.starts_with("`sbx ls --json` printed something Pail doesn't understand")
                && message.ends_with("NAME  STATUS"),
            "{message}"
        );
    }

    #[test]
    fn cloud_and_local_use_distinct_commands_and_inventory_keys() {
        let d = Dir::new("cloud-list");
        let script = r#"#!/bin/sh
case "$*" in
  "--no-input ls --json")
    echo '[{"name":"build","id":"local-id","status":"stopped","workspaces":["/repo"]}]' ;;
  "--no-input --cloud ls --json")
    echo '[{"name":"build","id":"sbx_123","status":"running","agent":"codex","workspaces":["/remote"]},{"id":"sbx_456","name":null,"agent":null,"status":"stopped"}]' ;;
  *) exit 3 ;;
esac
"#;
        let sbx = d.file("bin", "sbx", script, 0o755);
        let local = Local { sbx: &sbx };
        let cloud = DockerCloud { sbx: &sbx };
        let mut inventory = Inventory::default();
        inventory.apply(Listing::read(&local));
        inventory.apply(Listing::read(&cloud));
        let rows = &inventory.snapshot(cloud.id()).unwrap().sandboxes;
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].id, "sbx_123");
        assert_eq!(rows[0].name, "build");
        assert_eq!(rows[0].agent, "codex");
        assert_eq!(rows[0].status, "running");
        assert!(rows[0].workspaces.is_empty());
        assert_eq!(rows[1].name, "sbx_456");
        assert_eq!(inventory.live().count(), 3);
        assert_eq!(
            inventory.snapshot(local.id()).unwrap().sandboxes[0].workspaces,
            ["/repo"]
        );
    }

    #[test]
    fn empty_cloud_lists_and_unrecognized_responses_are_different() {
        for empty in ["[]", "null", "", "  \n"] {
            assert_eq!(parse_cloud_list(empty.as_bytes()), Ok(vec![]));
        }
        for bad in [
            "not json",
            "{}",
            r#"[{"name":"x","status":"running"}]"#,
            r#"[{"id":"sbx_a","status":"running"},{"id":"sbx_a","status":"stopped"}]"#,
            r#"[{"id":"sbx_a","status":"running"},{"id":"sbx_b"}]"#,
        ] {
            assert!(parse_cloud_list(bad.as_bytes()).is_err());
        }
    }

    #[test]
    fn cloud_failures_never_retry_locally_or_echo_private_output() {
        let d = Dir::new("cloud-errors");
        for (i, (reason, expected)) in [
            ("not signed in", "sbx login"),
            (
                "Cloud sandboxes require a Docker Agentic Platform subscription. sbx login",
                "subscription",
            ),
            ("connection refused", "unavailable"),
            ("unknown flag: --cloud", "Update Docker Sandboxes"),
        ]
        .into_iter()
        .enumerate()
        {
            let script = format!(
                "#!/bin/sh\n[ \"$*\" = '--no-input --cloud ls --json' ] || exit 0\necho '{reason} private-value' >&2\nexit 1\n"
            );
            let sbx = d.file(&i.to_string(), "sbx", &script, 0o755);
            let error = DockerCloud { sbx: &sbx }.list().unwrap_err();
            assert!(error.contains(expected), "{error}");
            assert!(!error.contains("private-value"));
        }
        let sbx = d.file("invalid", "sbx", "#!/bin/sh\necho 'private-value'\n", 0o755);
        let error = DockerCloud { sbx: &sbx }.list().unwrap_err();
        assert!(!error.contains("private-value"));
    }

    #[test]
    fn reads_every_global_account_pail_shows() {
        let d = Dir::new("account");
        // As sbx v0.56.0 lists them; github isn't one Pail shows.
        let script = "#!/bin/sh\n[ \"$*\" = '--no-input secret ls --global --json' ] || exit 3\ncat <<'EOF'\n{\"secrets\":[{\"scope\":\"global\",\"type\":\"service\",\"name\":\"openai\",\"secret\":\"(oauth configured)\"},{\"scope\":\"global\",\"type\":\"service\",\"name\":\"anthropic\",\"secret\":\"(stored)\"},{\"scope\":\"global\",\"type\":\"service\",\"name\":\"github\",\"secret\":\"(stored)\"}]}\nEOF\n";
        let sbx = d.file("bin dir", "sbx", script, 0o755);
        assert_eq!(
            accounts_with(&sbx, TIMEOUT),
            Ok(Accounts::from([
                (Service::OpenAi, "oauth".into()),
                (Service::Anthropic, "service".into()),
            ]))
        );
        let none = d.file(
            "none",
            "sbx",
            "#!/bin/sh\necho '{\"secrets\": []}'\n",
            0o755,
        );
        assert_eq!(accounts_with(&none, TIMEOUT), Ok(Accounts::new()));
    }

    #[test]
    fn a_key_goes_to_sbx_on_stdin_not_in_its_arguments() {
        let d = Dir::new("key");
        let got = d.0.join("got");
        // Records its arguments and what it read, then answers as sbx does.
        let script = format!(
            "#!/bin/sh\nprintf '%s ' \"$@\" > '{0}'\necho >> '{0}'\ncat >> '{0}'\necho 'Saved secret (global)'\n",
            got.display()
        );
        let sbx = d.file("bin dir", "sbx", &script, 0o755);
        for (service, id) in [
            (Service::OpenAi, "openai"),
            (Service::Anthropic, "anthropic"),
        ] {
            assert_eq!(save_key_with(&sbx, service, "sk-test 123", TIMEOUT), Ok(()));
            assert_eq!(
                std::fs::read_to_string(&got).unwrap(),
                format!("--no-input secret set {id} --force \nsk-test 123")
            );
        }
        // sbx repeating the key it was given, as an error might: Pail says only that it failed.
        let refused = d.file(
            "refused",
            "sbx",
            "#!/bin/sh\nkey=$(cat)\necho \"error: invalid key $key\" >&2\necho \"$key\"\nexit 1\n",
            0o755,
        );
        let said =
            save_key_with(&refused, Service::Anthropic, "sk-ant-secret", TIMEOUT).unwrap_err();
        assert_eq!(
            said,
            "sbx didn't save the key. Check that it's an Anthropic API key, then try again. (exit status: 1)"
        );
        assert!(!said.contains("sk-ant-secret"));
    }

    #[test]
    fn lists_a_sandboxs_ports_through_the_cli() {
        let d = Dir::new("ports");
        // As sbx v0.56.0 lists a stopped sandbox's ports: one with its Mac port, one without.
        let script = "#!/bin/sh\n[ \"$*\" = '--no-input port ls --json -- web' ] || exit 3\ncat <<'EOF'\n[{\"host_ip\":\"127.0.0.1\",\"host_port\":3000,\"sandbox_port\":3000,\"protocol\":\"tcp4\",\"inactive\":true},{\"host_ip\":\"127.0.0.1\",\"sandbox_port\":4000,\"protocol\":\"tcp4\",\"inactive\":true}]\nEOF\n";
        let sbx = d.file("bin dir", "sbx", script, 0o755);
        let got = ports_with(&sbx, "web", TIMEOUT).unwrap();
        assert_eq!(
            got[0],
            Port {
                host_ip: "127.0.0.1".into(),
                host_port: Some(3000),
                sandbox_port: 3000,
                protocol: "tcp4".into(),
                inactive: true,
            }
        );
        assert_eq!((got[1].host_port, got[1].sandbox_port), (None, 4000));

        let none = d.file("none", "sbx", "#!/bin/sh\necho '[]'\n", 0o755);
        assert_eq!(ports_with(&none, "web", TIMEOUT), Ok(vec![]));
        let gone = d.file(
            "gone",
            "sbx",
            "#!/bin/sh\necho \"error: sandbox 'web' not found\" >&2\necho '  try: sbx ls' >&2\nexit 1\n",
            0o755,
        );
        assert!(
            ports_with(&gone, "web", TIMEOUT)
                .unwrap_err()
                .starts_with("error: sandbox 'web' not found")
        );
    }

    #[test]
    fn publishes_and_unpublishes_one_binding() {
        let d = Dir::new("publish");
        let got = d.0.join("got");
        let script = format!(
            "#!/bin/sh\nprintf '%s ' \"$@\" > '{}'\necho '[]'\n",
            got.display()
        );
        let sbx = d.file("bin dir", "sbx", &script, 0o755);
        assert_eq!(publish(&sbx, "web", "8080:3000"), Ok(()));
        assert_eq!(
            std::fs::read_to_string(&got).unwrap(),
            "--no-input port publish --json -- web 8080:3000 "
        );
        let port = Port {
            host_ip: "::1".into(),
            host_port: Some(8080),
            sandbox_port: 3000,
            protocol: "tcp".into(),
            inactive: false,
        };
        assert_eq!(unpublish(&sbx, "web", &port), Ok(()));
        assert_eq!(
            std::fs::read_to_string(&got).unwrap(),
            "--no-input port unpublish --json -- web [::1]:8080:3000/tcp "
        );

        // As sbx v0.56.0 refuses a Mac port something else has.
        let busy = d.file(
            "busy",
            "sbx",
            "#!/bin/sh\necho '  ✓ sandbox web — started'\necho 'error: host port 3000 is already in use' >&2\nexit 1\n",
            0o755,
        );
        assert!(
            publish(&busy, "web", "3000:3000")
                .unwrap_err()
                .starts_with("error: host port 3000 is already in use")
        );
    }

    /// A request for `name` on `folder`, with no extra folders.
    fn request(name: &str, folder: &Path) -> Request {
        Request {
            name: name.into(),
            agent: "codex".into(),
            workspace: folder.into(),
            folders: Vec::new(),
            clone: false,
            cpus: None,
            memory_mib: None,
            env_files: Vec::new(),
        }
    }

    #[test]
    fn creates_through_the_cli_passing_the_folder_as_is() {
        let d = Dir::new("create");
        let folder = d.0.join("My Website");
        // Exits 3 unless it gets exactly these arguments, the folder as one with its space.
        let script = format!(
            "#!/bin/sh\n[ $# -eq 7 ] && [ \"$1 $2 $3 $4 $5 $6\" = '--no-input create --no-progress --name codex-my-website codex' ] && [ \"$7\" = '{}' ] || exit 3\necho '  ✓ Created sandbox codex-my-website'\n",
            folder.display()
        );
        let sbx = d.file("bin dir", "sbx", &script, 0o755);
        assert_eq!(
            create_with(&sbx, &request("codex-my-website", &folder), TIMEOUT),
            Ok(())
        );
        assert_eq!(
            create_with(&sbx, &request("other", &folder), TIMEOUT),
            Err("sbx exit status: 3".into())
        );
    }

    #[test]
    fn extra_folders_follow_the_workspace_each_as_one_argument() {
        let d = Dir::new("create-folders");
        let folder = d.0.join("site");
        let docs = d.0.join("My Docs");
        let out = d.0.join("out");
        // Exits 3 unless the folders follow the workspace, the read-only one with :ro.
        let script = format!(
            "#!/bin/sh\n[ $# -eq 9 ] && [ \"$7\" = '{}' ] && [ \"$8\" = '{}:ro' ] && [ \"$9\" = '{}' ] || exit 3\n",
            folder.display(),
            docs.display(),
            out.display()
        );
        let sbx = d.file("bin dir", "sbx", &script, 0o755);
        let request = Request {
            folders: vec![
                Folder {
                    path: docs,
                    read_only: true,
                },
                Folder {
                    path: out,
                    read_only: false,
                },
            ],
            ..request("codex-site", &folder)
        };
        assert_eq!(create_with(&sbx, &request, TIMEOUT), Ok(()));
    }

    #[test]
    fn env_files_go_by_path_before_the_agent() {
        let d = Dir::new("create-env");
        let folder = d.0.join("site");
        let (first, second) = (d.0.join("My Env/.env"), d.0.join("local.env"));
        // Exits 3 unless each file follows its own --env-file, before the agent.
        let script = format!(
            "#!/bin/sh\n[ $# -eq 11 ] && [ \"$6 $8\" = '--env-file --env-file' ] && [ \"$7\" = '{}' ] && [ \"$9\" = '{}' ] && [ \"${{10}}\" = codex ] || exit 3\n",
            first.display(),
            second.display()
        );
        let sbx = d.file("bin dir", "sbx", &script, 0o755);
        let request = Request {
            env_files: vec![first, second],
            ..request("codex-site", &folder)
        };
        assert_eq!(create_with(&sbx, &request, TIMEOUT), Ok(()));
    }

    /// sbx v0.56.0 repeats the line it stopped at for some env files; Pail doesn't.
    #[test]
    fn a_refused_env_file_isnt_repeated() {
        let d = Dir::new("create-env-refused");
        let refused = d.file(
            "refused",
            "sbx",
            "#!/bin/sh\necho \"error: read env-file: invalid env file (/x/.env): no variable name on line '=sk-secret'\" >&2\necho '  try: sbx create --help' >&2\nexit 1\n",
            0o755,
        );
        let with_env = Request {
            env_files: vec!["/x/.env".into()],
            ..request("pail", Path::new("/tmp"))
        };
        let said = create_with(&refused, &with_env, TIMEOUT).unwrap_err();
        assert_eq!(said, ENV_FILE_REFUSED);
        assert!(!said.contains("sk-secret"));
        // Nor when sbx says it some other way: with env files, nothing sbx printed is shown.
        let reworded = d.file(
            "reworded",
            "sbx",
            "#!/bin/sh\necho \"error: bad variable on line '=sk-secret'\" >&2\nexit 1\n",
            0o755,
        );
        let said = create_with(&reworded, &with_env, TIMEOUT).unwrap_err();
        assert!(said.starts_with(CREATE_FAILED_WITH_ENV), "{said}");
        assert!(!said.contains("sk-secret"));
    }

    #[test]
    fn a_failed_create_says_what_went_wrong_from_the_error_on() {
        let d = Dir::new("create-fails");
        let tmp = request("pail", Path::new("/tmp"));
        // What sbx v0.55.0 printed for a name already taken.
        let taken = d.file("taken", "sbx", "#!/bin/sh\necho '  ○ codex — now ships as a kit; resolving docker.io/sbx/codex:latest' >&2\necho \"error: sandbox 'pail' already exists; connect to the existing sandbox\" >&2\necho '  try: sbx run --name pail' >&2\nexit 1\n", 0o755);
        assert_eq!(create_with(&taken, &tmp, TIMEOUT),
            Err("error: sandbox 'pail' already exists; connect to the existing sandbox\n  try: sbx run --name pail".into()));
        let plain = d.file(
            "plain",
            "sbx",
            "#!/bin/sh\necho 'daemon not running' >&2\nexit 1\n",
            0o755,
        );
        assert_eq!(
            create_with(&plain, &tmp, TIMEOUT),
            Err("daemon not running".into())
        );
        let slow = d.file("slow", "sbx", "#!/bin/sh\nsleep 5\n", 0o755);
        assert_eq!(
            create_with(&slow, &tmp, Duration::from_millis(200)),
            Err("sbx create didn't finish within 0.2 seconds.".into())
        );
    }

    #[test]
    fn removes_one_sandbox_through_the_cli_by_name() {
        let d = Dir::new("rm");
        let script = "#!/bin/sh\n[ $# -eq 5 ] && [ \"$1 $2 $3 $4 $5\" = '--no-input rm --force -- codex-pail' ] || exit 3\necho 'Removed sandbox codex-pail'\n";
        let sbx = d.file("bin dir", "sbx", script, 0o755);
        assert_eq!(remove_with(&sbx, "codex-pail", TIMEOUT), Ok(()));
        assert_eq!(
            remove_with(&sbx, "--all", TIMEOUT),
            Err("sbx exit status: 3".into()),
            "a name is only ever a name"
        );
        // What sbx v0.55.0 printed for a name that's gone.
        let gone = d.file("gone", "sbx", "#!/bin/sh\necho \"error: sandbox 'codex-pail' not found\" >&2\necho '  try: sbx ls' >&2\nexit 1\n", 0o755);
        assert_eq!(
            remove_with(&gone, "codex-pail", TIMEOUT),
            Err("error: sandbox 'codex-pail' not found\n  try: sbx ls".into())
        );
    }

    #[test]
    fn stops_through_the_cli_by_name() {
        let d = Dir::new("stop");
        let script = "#!/bin/sh\n[ $# -eq 4 ] && [ \"$1 $2 $3 $4\" = '--no-input stop -- codex-pail' ] || exit 3\necho 'Stopped sandbox codex-pail'\n";
        let sbx = d.file("bin dir", "sbx", script, 0o755);
        assert_eq!(stop_with(&sbx, "codex-pail", TIMEOUT), Ok(()));
        assert_eq!(
            stop_with(&sbx, "other", TIMEOUT),
            Err("sbx exit status: 3".into())
        );
        // What sbx v0.55.0 printed for a name that's gone.
        let gone = d.file("gone", "sbx", "#!/bin/sh\necho \"error: sandbox 'codex-pail' not found\" >&2\necho '  try: sbx ls' >&2\nexit 1\n", 0o755);
        assert_eq!(
            stop_with(&gone, "codex-pail", TIMEOUT),
            Err("error: sandbox 'codex-pail' not found\n  try: sbx ls".into())
        );
        let slow = d.file("slow", "sbx", "#!/bin/sh\nsleep 5\n", 0o755);
        assert_eq!(
            stop_with(&slow, "codex-pail", Duration::from_millis(200)),
            Err("sbx stop didn't finish within 0.2 seconds.".into())
        );
    }
}
