//! Docker's local `sbx` CLI: finding it and running it. Everything here blocks, so the app calls
//! it from a background task.

use std::ffi::OsStr;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

/// The only supported install on macOS: `brew trust docker/tap`, then `brew install docker/tap/sbx`.
pub const INSTALL_DOCS: &str = "https://docs.docker.com/ai/sandboxes/install/";
pub const INSTALL_COMMANDS: &str = "brew trust docker/tap\nbrew install docker/tap/sbx";

/// Names the `sbx` to use instead of searching for one: a custom install, or a path that doesn't
/// exist to try the missing-CLI screen.
const OVERRIDE: &str = "PAIL_SBX";

/// Homebrew's bin folders on Apple silicon and Intel. An app launched from Finder gets launchd's
/// `PATH` (`/usr/bin:/bin:/usr/sbin:/sbin`), which has neither.
const HOMEBREW_BINS: &[&str] = &["/opt/homebrew/bin", "/usr/local/bin"];

/// What Pail knows about the CLI.
#[derive(Clone, Debug, PartialEq)]
pub enum Cli {
    Checking,
    /// `sbx version` answered.
    Ready { path: PathBuf, version: String },
    /// No `sbx` on `PATH`, in Homebrew's folders, or at `PAIL_SBX`.
    Missing,
    /// Found, but `sbx version` failed or answered with something Pail doesn't understand.
    Failed { message: String },
}

/// Finds `sbx` and asks it for its version.
pub fn check() -> Cli {
    let found = match std::env::var_os(OVERRIDE) {
        Some(path) => Some(PathBuf::from(path)).filter(|p| is_executable(p)),
        None => find(std::env::var_os("PATH").as_deref(), HOMEBREW_BINS),
    };
    match found {
        Some(path) => version(path),
        None => Cli::Missing,
    }
}

/// The first executable `sbx` in `path`'s folders, then in `extra`. Relative folders in `path`
/// are skipped: they'd resolve against wherever Pail happened to start.
fn find(path: Option<&OsStr>, extra: &[&str]) -> Option<PathBuf> {
    let dirs = path.into_iter().flat_map(std::env::split_paths).filter(|d| d.is_absolute());
    dirs.chain(extra.iter().map(PathBuf::from)).map(|d| d.join("sbx")).find(|p| is_executable(p))
}

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn version(path: PathBuf) -> Cli {
    match run(&path, &["version", "--json"]) {
        Err(e) => Cli::Failed { message: format!("Couldn't run {}: {e}", path.display()) },
        Ok(out) if !out.status.success() => Cli::Failed { message: failure(&out) },
        Ok(out) => match parse_version(&out.stdout) {
            Some(version) => Cli::Ready { path, version },
            None => Cli::Failed { message: format!("`sbx version --json` printed something Pail doesn't understand:\n{}", String::from_utf8_lossy(&out.stdout).trim()) },
        },
    }
}

/// Runs `sbx` with each argument passed as is, never through a shell, so spaces and punctuation in
/// names and paths need no quoting.
fn run(sbx: &Path, args: &[&str]) -> std::io::Result<Output> {
    Command::new(sbx).args(args).stdin(Stdio::null()).output()
}

/// What a failed command said, preferring its error output.
fn failure(out: &Output) -> String {
    let said = |bytes: &[u8]| Some(String::from_utf8_lossy(bytes).trim().to_owned()).filter(|s| !s.is_empty());
    said(&out.stderr).or_else(|| said(&out.stdout)).unwrap_or_else(|| format!("sbx {}", out.status))
}

/// `{"client": {"version": "v0.55.0", ...}, "server": {...}}` gives `v0.55.0`.
fn parse_version(json: &[u8]) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct Version { client: Client }
    #[derive(serde::Deserialize)]
    struct Client { version: String }
    serde_json::from_slice::<Version>(json).ok().map(|v| v.client.version)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsString;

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

        fn sub(&self, sub: &str) -> String { self.0.join(sub).to_str().unwrap().to_owned() }
    }

    impl Drop for Dir {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }

    fn joined(dirs: &[&str]) -> OsString { std::env::join_paths(dirs).unwrap() }

    #[test]
    fn finds_sbx_on_path_before_homebrew() {
        let d = Dir::new("path-first");
        let on_path = d.file("path", "sbx", "", 0o755);
        d.file("brew", "sbx", "", 0o755);
        assert_eq!(find(Some(&joined(&[&d.sub("path")])), &[&d.sub("brew")]), Some(on_path));
    }

    #[test]
    fn falls_back_to_homebrew_with_launchds_path() {
        let d = Dir::new("fallback");
        let brew = d.file("brew", "sbx", "", 0o755);
        assert_eq!(find(Some(OsStr::new("/usr/bin:/bin:/usr/sbin:/sbin")), &[&d.sub("brew")]), Some(brew.clone()));
        assert_eq!(find(None, &[&d.sub("brew")]), Some(brew));
    }

    #[test]
    fn skips_files_that_cant_run_relative_folders_and_folders_named_sbx() {
        let d = Dir::new("skips");
        d.file("plain", "sbx", "", 0o644);
        std::fs::create_dir_all(d.0.join("folder/sbx")).unwrap();
        let path = joined(&["", ".", &d.sub("plain"), &d.sub("folder")]);
        assert_eq!(find(Some(&path), &[]), None);
    }

    #[test]
    fn reads_the_version_from_a_cli_at_a_path_with_spaces() {
        let d = Dir::new("version");
        // Fails unless the arguments arrive separately and unchanged.
        let sbx = d.file("bin dir", "sbx", "#!/bin/sh\n[ \"$1\" = version ] && [ \"$2\" = --json ] && [ $# -eq 2 ] || exit 3\necho '{\"client\":{\"version\":\"v9.9.9\"},\"server\":{\"state\":\"running\"}}'\n", 0o755);
        assert_eq!(version(sbx.clone()), Cli::Ready { path: sbx, version: "v9.9.9".into() });
    }

    #[test]
    fn a_failing_cli_reports_what_it_said() {
        let d = Dir::new("fails");
        let sbx = d.file("bin", "sbx", "#!/bin/sh\necho 'daemon not running' >&2\nexit 1\n", 0o755);
        assert_eq!(version(sbx), Cli::Failed { message: "daemon not running".into() });
        let quiet = d.file("quiet", "sbx", "#!/bin/sh\nexit 2\n", 0o755);
        assert_eq!(version(quiet), Cli::Failed { message: "sbx exit status: 2".into() });
    }

    #[test]
    fn unexpected_output_fails_with_what_was_printed() {
        let d = Dir::new("garbled");
        let sbx = d.file("bin", "sbx", "#!/bin/sh\necho 'sbx version v1'\n", 0o755);
        let Cli::Failed { message } = version(sbx) else { panic!("expected a failure") };
        assert!(message.ends_with("sbx version v1"), "{message}");
    }

    #[test]
    fn parses_the_installed_clis_version_output() {
        let json = br#"{"client":{"version":"v0.55.0","revision":"4e3a","build_id":"1"},"server":{"state":"running","version":"v0.55.0","api_version":"0.58.0"}}"#;
        assert_eq!(parse_version(json).as_deref(), Some("v0.55.0"));
        assert_eq!(parse_version(b"{}"), None);
    }
}
