//! Docker's local `sbx` CLI: finding it and running it. Everything here blocks, so the app calls
//! it from a background task.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

/// The only supported install on macOS: `brew trust docker/tap`, then `brew install docker/tap/sbx`.
pub const INSTALL_DOCS: &str = "https://docs.docker.com/ai/sandboxes/install/";
pub const INSTALL_COMMANDS: &str = "brew trust docker/tap\nbrew install docker/tap/sbx";

/// Names the `sbx` to use instead of searching for one: a custom install, or a path that doesn't
/// exist to try the missing-CLI screen. Must be absolute.
const OVERRIDE: &str = "PAIL_SBX";

/// How long `sbx` gets to answer before Pail gives up on it and offers Retry.
const TIMEOUT: Duration = Duration::from_secs(15);

/// How much of a failed command's output Pail shows: the end, where the error usually is.
const FAILURE_LINES: usize = 12;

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
    check_with(std::env::var_os(OVERRIDE), std::env::var_os("PATH").as_deref(), HOMEBREW_BINS, TIMEOUT)
}

/// [`check`] with the environment and the fallback folders passed in.
fn check_with(over: Option<OsString>, path: Option<&OsStr>, extra: &[&str], timeout: Duration) -> Cli {
    let found = match over.map(PathBuf::from) {
        // A bare name would be checked in the working folder but run from `PATH`.
        Some(p) if !p.is_absolute() => return Cli::Failed { message: format!("{OVERRIDE} must be an absolute path, not \"{}\".", p.display()) },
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
    let dirs = path.into_iter().flat_map(std::env::split_paths).filter(|d| d.is_absolute());
    dirs.chain(extra.iter().map(PathBuf::from)).map(|d| d.join("sbx")).find(|p| is_executable(p))
}

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

fn version(path: PathBuf, timeout: Duration) -> Cli {
    match run(&path, &["version", "--json"], timeout) {
        Err(e) if e.kind() == io::ErrorKind::TimedOut => Cli::Failed { message: e.to_string() },
        Err(e) => Cli::Failed { message: format!("Couldn't run {}: {e}", path.display()) },
        Ok(out) if !out.status.success() => Cli::Failed { message: failure(&out) },
        Ok(out) => match parse_version(&out.stdout) {
            Some(version) => Cli::Ready { path, version },
            None => Cli::Failed { message: format!("`sbx version --json` printed something Pail doesn't understand:\n{}", String::from_utf8_lossy(&out.stdout).trim()) },
        },
    }
}

/// Runs `sbx` with each argument passed as is, never through a shell, so spaces and punctuation in
/// names and paths need no quoting. `--no-input` makes a command that would prompt fail instead,
/// and one that hasn't finished within `timeout` is killed.
fn run(sbx: &Path, args: &[&str], timeout: Duration) -> io::Result<Output> {
    let mut child = Command::new(sbx).arg("--no-input").args(args)
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    // Read both pipes as they fill, so a chatty command can't block on a full one.
    let (stdout, stderr) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(status) = child.try_wait()? { break status }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            let command = args.first().map_or("sbx".to_owned(), |c| format!("sbx {c}"));
            return Err(io::Error::new(io::ErrorKind::TimedOut, format!("{command} didn't finish within {} seconds.", timeout.as_secs_f32())));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // Something `sbx` started can keep the pipes open after it exits; don't wait past the deadline.
    let rest = deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(100));
    let read = |rx: Receiver<Vec<u8>>| rx.recv_timeout(rest).unwrap_or_default();
    Ok(Output { status, stdout: read(stdout), stderr: read(stderr) })
}

/// Reads `pipe` to its end on a thread of its own.
fn drain(pipe: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (tx, rx) = mpsc::channel();
    if let Some(mut pipe) = pipe {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            let _ = tx.send(bytes);
        });
    }
    rx
}

/// What a failed command said, preferring its error output, cut to its last few lines.
fn failure(out: &Output) -> String {
    let said = |bytes: &[u8]| Some(String::from_utf8_lossy(bytes).trim().to_owned()).filter(|s| !s.is_empty());
    let said = said(&out.stderr).or_else(|| said(&out.stdout)).unwrap_or_else(|| format!("sbx {}", out.status));
    let lines: Vec<&str> = said.lines().collect();
    match lines.len().checked_sub(FAILURE_LINES) {
        Some(cut) if cut > 0 => format!("…\n{}", lines[cut..].join("\n")),
        _ => said,
    }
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
    fn skips_files_that_cant_run_and_folders_named_sbx() {
        let d = Dir::new("skips");
        d.file("plain", "sbx", "", 0o644);
        std::fs::create_dir_all(d.0.join("folder/sbx")).unwrap();
        assert_eq!(find(Some(&joined(&[&d.sub("plain"), &d.sub("folder")])), &[]), None);
    }

    #[test]
    fn skips_relative_folders_even_when_they_hold_an_sbx() {
        let d = Dir::new("relative");
        d.file("rel", "sbx", "", 0o755);
        // The same folder, spelled relative to the working folder.
        let cwd = std::env::current_dir().unwrap();
        let up = "../".repeat(cwd.components().count() - 1);
        let relative = format!("{up}{}", d.sub("rel").trim_start_matches('/'));
        assert!(is_executable(&Path::new(&relative).join("sbx")), "the relative folder does hold an sbx");
        assert_eq!(find(Some(&joined(&[&relative])), &[]), None);
    }

    #[test]
    fn reads_the_version_from_a_cli_at_a_path_with_spaces() {
        let d = Dir::new("version");
        // Fails unless the arguments arrive separately and unchanged.
        let sbx = d.file("bin dir", "sbx", "#!/bin/sh\n[ \"$1\" = --no-input ] && [ \"$2\" = version ] && [ \"$3\" = --json ] && [ $# -eq 3 ] || exit 3\necho '{\"client\":{\"version\":\"v9.9.9\"},\"server\":{\"state\":\"running\"}}'\n", 0o755);
        assert_eq!(version(sbx.clone(), TIMEOUT), Cli::Ready { path: sbx, version: "v9.9.9".into() });
    }

    #[test]
    fn a_failing_cli_reports_what_it_said() {
        let d = Dir::new("fails");
        let sbx = d.file("bin", "sbx", "#!/bin/sh\necho 'daemon not running' >&2\nexit 1\n", 0o755);
        assert_eq!(version(sbx, TIMEOUT), Cli::Failed { message: "daemon not running".into() });
        let quiet = d.file("quiet", "sbx", "#!/bin/sh\nexit 2\n", 0o755);
        assert_eq!(version(quiet, TIMEOUT), Cli::Failed { message: "sbx exit status: 2".into() });
    }

    #[test]
    fn unexpected_output_fails_with_what_was_printed() {
        let d = Dir::new("garbled");
        let sbx = d.file("bin", "sbx", "#!/bin/sh\necho 'sbx version v1'\n", 0o755);
        let Cli::Failed { message } = version(sbx, TIMEOUT) else { panic!("expected a failure") };
        assert!(message.ends_with("sbx version v1"), "{message}");
    }

    #[test]
    fn a_long_failure_keeps_only_its_last_lines() {
        let d = Dir::new("long");
        let sbx = d.file("bin", "sbx", "#!/bin/sh\nfor i in $(seq 1 40); do echo \"line $i\" >&2; done\nexit 1\n", 0o755);
        let Cli::Failed { message } = version(sbx, TIMEOUT) else { panic!("expected a failure") };
        let lines: Vec<&str> = message.lines().collect();
        assert_eq!(lines.len(), FAILURE_LINES + 1, "{message}");
        assert_eq!((lines[0], lines[1], lines[FAILURE_LINES]), ("…", "line 29", "line 40"));
    }

    #[test]
    fn a_cli_that_doesnt_answer_is_given_up_on() {
        let d = Dir::new("hangs");
        // The `sleep` outlives the killed shell and keeps the output pipes open.
        let sbx = d.file("bin", "sbx", "#!/bin/sh\nsleep 30\n", 0o755);
        let start = Instant::now();
        let got = version(sbx, Duration::from_millis(300));
        assert!(start.elapsed() < Duration::from_secs(3), "took {:?}", start.elapsed());
        assert_eq!(got, Cli::Failed { message: "sbx version didn't finish within 0.3 seconds.".into() });
    }

    #[test]
    fn pail_sbx_wins_over_path_and_must_be_absolute() {
        let d = Dir::new("override");
        let answers = |v: &str| format!("#!/bin/sh\necho '{{\"client\":{{\"version\":\"{v}\"}}}}'\n");
        let chosen = d.file("chosen", "sbx", &answers("v1-chosen"), 0o755);
        d.file("path", "sbx", &answers("v1-path"), 0o755);
        let path = joined(&[&d.sub("path")]);
        let check = |over: Option<&str>| check_with(over.map(OsString::from), Some(&path), &[], TIMEOUT);

        assert_eq!(check(Some(chosen.to_str().unwrap())), Cli::Ready { path: chosen.clone(), version: "v1-chosen".into() });
        assert_eq!(check(None), Cli::Ready { path: d.0.join("path/sbx"), version: "v1-path".into() });
        assert_eq!(check(Some(&d.sub("nowhere/sbx"))), Cli::Missing, "an override that isn't there doesn't fall back to PATH");
        let Cli::Failed { message } = check(Some("sbx")) else { panic!("a bare name is refused") };
        assert!(message.contains("absolute"), "{message}");
    }

    #[test]
    fn parses_the_installed_clis_version_output() {
        let json = br#"{"client":{"version":"v0.55.0","revision":"4e3a","build_id":"1"},"server":{"state":"running","version":"v0.55.0","api_version":"0.58.0"}}"#;
        assert_eq!(parse_version(json).as_deref(), Some("v0.55.0"));
        assert_eq!(parse_version(b"{}"), None);
    }
}
