//! Running a [`Job`] in Rex, through the `rex` command-line tool inside Rex.app. Each job title
//! (a sandbox's name, for its agent) gets a Rex session named after it: the first run creates it,
//! and later ones add a tab to it. Stopping the sandbox closes its tabs, and then its session. Rex shows the session straight away when its Remote Control setting allows Pail to ask;
//! otherwise it's in Rex's sidebar. Everything here blocks, so the app calls it from a background
//! task.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::cli::process;
use crate::cli::session::Job;
#[cfg(test)]
use crate::sandbox::Sandbox;

/// How long each `rex` call gets. Rex's own limit for a request is 10 seconds.
const TIMEOUT: Duration = Duration::from_secs(15);

/// How long a stopped sandbox's tabs get to close, as its agents exit, before Pail leaves its
/// session be.
const CLOSING: Duration = Duration::from_secs(3);

/// Where Rex keeps its command-line tool inside the app.
const CLI_IN_APP: &str = "Contents/Helpers/Rex Server.rex/Contents/MacOS/rex";

/// An installed Rex: the app, which Pail brings to the front, and its command-line tool.
#[derive(Clone, Debug, PartialEq)]
pub struct Rex {
    pub app: PathBuf,
    pub cli: PathBuf,
}

/// Rex in /Applications or ~/Applications, when its command-line tool is there too.
pub fn find() -> Option<Rex> {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let folders = [
        Some(PathBuf::from("/Applications")),
        home.map(|h| h.join("Applications")),
    ];
    folders
        .into_iter()
        .flatten()
        .map(|folder| folder.join("Rex.app"))
        .find_map(|app| {
            let cli = app.join(CLI_IN_APP);
            cli.is_file().then_some(Rex { app, cli })
        })
}

/// Runs `job` in its Rex session, from its folder, and returns the session's ID.
pub fn open(rex: &Path, job: &Job) -> Result<String, String> {
    open_with(rex, job, TIMEOUT)
}

/// `sandbox`'s agent, as [`open`] runs it.
#[cfg(test)]
fn agent_with(
    rex: &Path,
    sbx: &Path,
    sandbox: &Sandbox,
    timeout: Duration,
) -> Result<String, String> {
    open_with(rex, &Job::agent(sbx, sandbox), timeout)
}

fn open_with(rex: &Path, job: &Job, timeout: Duration) -> Result<String, String> {
    let name = job.title.as_str();
    let cwd = folder(job.cwd.as_deref());
    let keep: &[&OsStr] = if job.keep_open {
        &["--keep-open".as_ref()]
    } else {
        &[]
    };
    let command = std::iter::once(OsStr::new("--")).chain(job.argv.iter().map(OsStr::new));
    let session = match sessions(rex, timeout)?
        .into_iter()
        .find(|s| s.label == name)
    {
        Some(session) => {
            let mut args: Vec<&OsStr> = vec![
                "window".as_ref(),
                "new".as_ref(),
                "--session".as_ref(),
                session.session_id.as_ref(),
                "--cwd".as_ref(),
                cwd.as_ref(),
            ];
            args.extend(keep);
            args.push(job.window().as_ref());
            args.extend(command);
            call(rex, &args, timeout)?;
            session.session_id
        }
        None => {
            let mut args: Vec<&OsStr> = vec![
                "new".as_ref(),
                "--cwd".as_ref(),
                cwd.as_ref(),
                "--window".as_ref(),
                job.window().as_ref(),
                "--json".as_ref(),
            ];
            args.extend(keep);
            args.push(name.as_ref());
            args.extend(command);
            let out = call(rex, &args, timeout)?;
            #[derive(Deserialize)]
            struct Created {
                session_id: String,
            }
            serde_json::from_slice::<Created>(&out)
                .map_err(|e| not_understood("rex new", &out, e))?
                .session_id
        }
    };
    // Rex's Remote Control setting decides whether it lets Pail switch to the session; when it
    // doesn't, the session waits in Rex's sidebar, so a refusal isn't an error.
    let _ = select(rex, &session, timeout);
    Ok(session)
}

/// Ends `session`, one [`open`] made or added to, once it has no tabs left, as happens when its
/// sandbox stops and the agents in it exit. A session still showing something, such as a shell
/// opened beside the agent, stays, and so does one whose tabs don't close within [`CLOSING`].
pub fn close_if_empty(rex: &Path, session: &str) -> Result<(), String> {
    close_with(rex, session, TIMEOUT, CLOSING)
}

fn close_with(
    rex: &Path,
    session: &str,
    timeout: Duration,
    closing: Duration,
) -> Result<(), String> {
    let until = Instant::now() + closing;
    // The last count comes right before the kill.
    while tabs(rex, session, timeout)? > 0 {
        if Instant::now() >= until {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    call(rex, &["kill", session], timeout).map(drop)
}

/// How many tabs (Rex's windows) `session` has.
fn tabs(rex: &Path, session: &str, timeout: Duration) -> Result<usize, String> {
    #[derive(Deserialize)]
    struct Windows {
        windows: Vec<serde_json::Value>,
    }
    let out = call(
        rex,
        &["window", "ls", "--session", session, "--json"],
        timeout,
    )?;
    serde_json::from_slice::<Windows>(&out)
        .map(|w| w.windows.len())
        .map_err(|e| not_understood("rex window ls --json", &out, e))
}

/// `cwd` while it's a folder, otherwise the home folder.
fn folder(cwd: Option<&str>) -> PathBuf {
    let home = || {
        std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"))
    };
    cwd.map(PathBuf::from)
        .filter(|w| w.is_dir())
        .unwrap_or_else(home)
}

#[derive(Deserialize)]
struct Session {
    session_id: String,
    #[serde(default)]
    label: String,
}

fn sessions(rex: &Path, timeout: Duration) -> Result<Vec<Session>, String> {
    #[derive(Deserialize)]
    struct Listed {
        sessions: Vec<Session>,
    }
    let out = call(rex, &["ls", "--json"], timeout)?;
    serde_json::from_slice::<Listed>(&out)
        .map(|l| l.sessions)
        .map_err(|e| not_understood("rex ls --json", &out, e))
}

/// Asks the Rex app to show `session`. Rex lists itself and command-line tools as clients; the
/// app is the one of kind `app`.
fn select(rex: &Path, session: &str, timeout: Duration) -> Result<(), String> {
    #[derive(Deserialize)]
    struct Clients {
        clients: Vec<Client>,
    }
    #[derive(Deserialize)]
    struct Client {
        client_id: String,
        info: Option<Info>,
    }
    #[derive(Deserialize)]
    struct Info {
        kind: String,
    }
    let out = call(rex, &["client", "ls", "--json"], timeout)?;
    let clients = serde_json::from_slice::<Clients>(&out)
        .map_err(|e| not_understood("rex client ls --json", &out, e))?;
    let app = clients
        .clients
        .into_iter()
        .find(|c| c.info.as_ref().is_some_and(|i| i.kind == "app"))
        .ok_or("The Rex app isn't open.")?;
    let target = format!("session_id={session}");
    call(
        rex,
        &["--client", &app.client_id, "do", "session.select", &target],
        timeout,
    )
    .map(drop)
}

/// Runs `rex` and returns what it printed, or what went wrong.
fn call<A: AsRef<OsStr>>(rex: &Path, args: &[A], timeout: Duration) -> Result<Vec<u8>, String> {
    match process::output(rex, args, timeout) {
        Ok(out) if out.status.success() => Ok(out.stdout),
        Ok(out) => Err(process::failure(rex, &out)),
        Err(e) => Err(process::not_run(rex, e)),
    }
}

fn not_understood(command: &str, stdout: &[u8], why: serde_json::Error) -> String {
    process::last_lines(format!(
        "`{command}` printed something Pail doesn't understand ({why}):\n{}",
        String::from_utf8_lossy(stdout).trim()
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// A folder with a fake `rex` that logs each call's arguments, one call a line with `|` after
    /// each argument, and answers `ls` with `sessions`.
    struct Fake {
        dir: PathBuf,
    }

    impl Fake {
        fn new(test: &str, sessions: &str, select_fails: bool) -> Fake {
            let dir =
                std::env::temp_dir().join(format!("pail test {}-rex-{test}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("sessions.json"), sessions).unwrap();
            let script = format!(
                r#"#!/bin/sh
for a in "$@"; do printf '%s|' "$a"; done >> '{log}'
echo >> '{log}'
case "$1" in
  ls) cat '{sessions}' ;;
  new) echo '{{"session_id":"session:new"}}' ;;
  window)
    if [ "$2" = ls ]; then
      # One tab while tabs-left counts down, then none.
      n=$(cat '{tabs}' 2>/dev/null || echo 0)
      if [ "$n" -gt 0 ]; then echo $((n - 1)) > '{tabs}'; echo '{{"windows":[{{"window_id":"window:1"}}]}}'; else echo '{{"windows":[]}}'; fi
    else echo '{{"window_id":"window:1","block_ids":["block:1"]}}'; fi ;;
  kill) ;;
  client) echo '{{"clients":[{{"client_id":"client:cli","info":{{"kind":"cli"}}}},{{"client_id":"client:old"}},{{"client_id":"client:app","info":{{"kind":"app"}}}}]}}' ;;
  --client) {select} ;;
esac
"#,
                log = dir.join("calls.log").display(),
                sessions = dir.join("sessions.json").display(),
                tabs = dir.join("tabs-left").display(),
                select = if select_fails {
                    "echo 'Remote Control is off.' >&2; exit 1"
                } else {
                    "exit 0"
                }
            );
            let cli = dir.join("rex");
            std::fs::write(&cli, script).unwrap();
            std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
            Fake { dir }
        }

        fn cli(&self) -> PathBuf {
            self.dir.join("rex")
        }

        /// `window ls` lists a tab for the next `n` calls, then none.
        fn tabs_for(&self, n: usize) {
            std::fs::write(self.dir.join("tabs-left"), n.to_string()).unwrap()
        }

        fn calls(&self) -> Vec<String> {
            std::fs::read_to_string(self.dir.join("calls.log"))
                .unwrap_or_default()
                .lines()
                .map(str::to_owned)
                .collect()
        }
    }

    impl Drop for Fake {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn sandbox(name: &str, workspace: &Path) -> Sandbox {
        Sandbox {
            name: name.into(),
            workspaces: vec![workspace.display().to_string()],
            ..Sandbox::default()
        }
    }

    const NO_SESSIONS: &str =
        r#"{"sessions":[{"session_id":"session:other","label":"shy-forest"}]}"#;

    #[test]
    fn the_first_open_creates_a_session_named_for_the_sandbox_and_shows_it() {
        let fake = Fake::new("first", NO_SESSIONS, false);
        let work = fake.dir.join("My Website");
        std::fs::create_dir_all(&work).unwrap();
        let sbx = Path::new("/opt/homebrew/bin/sbx");
        assert_eq!(
            agent_with(
                &fake.cli(),
                sbx,
                &sandbox("codex-my-website", &work),
                TIMEOUT
            ),
            Ok("session:new".into())
        );
        assert_eq!(
            fake.calls(),
            [
                "ls|--json|".to_owned(),
                format!(
                    "new|--cwd|{}|--window|codex-my-website|--json|codex-my-website|--|/opt/homebrew/bin/sbx|run|--name|codex-my-website|",
                    work.display()
                ),
                "client|ls|--json|".to_owned(),
                "--client|client:app|do|session.select|session_id=session:new|".to_owned(),
            ]
        );
    }

    #[test]
    fn a_later_open_adds_a_tab_to_its_session() {
        let fake = Fake::new(
            "again",
            r#"{"sessions":[{"session_id":"session:other","label":"shy-forest"},{"session_id":"session:mine","label":"codex-pail"}]}"#,
            false,
        );
        let work = fake.dir.clone();
        assert_eq!(
            agent_with(
                &fake.cli(),
                Path::new("/opt/sbx"),
                &sandbox("codex-pail", &work),
                TIMEOUT
            ),
            Ok("session:mine".into())
        );
        assert_eq!(
            fake.calls()[1],
            format!(
                "window|new|--session|session:mine|--cwd|{}|codex-pail|--|/opt/sbx|run|--name|codex-pail|",
                work.display()
            )
        );
        assert_eq!(
            fake.calls()[3],
            "--client|client:app|do|session.select|session_id=session:mine|"
        );
    }

    #[test]
    fn a_shell_is_a_tab_of_its_own_in_the_sandboxs_session() {
        let fake = Fake::new(
            "shell",
            r#"{"sessions":[{"session_id":"session:mine","label":"codex-pail"}]}"#,
            false,
        );
        let work = fake.dir.clone();
        let job = Job::shell(Path::new("/opt/sbx"), &sandbox("codex-pail", &work));
        assert_eq!(
            open_with(&fake.cli(), &job, TIMEOUT),
            Ok("session:mine".into())
        );
        assert_eq!(
            fake.calls()[1],
            format!(
                "window|new|--session|session:mine|--cwd|{}|codex-pail shell|--|/opt/sbx|exec|-it|--|codex-pail|bash|-l|",
                work.display()
            )
        );

        // Before the agent's been opened, the session is still the sandbox's.
        let fake = Fake::new("shell-first", NO_SESSIONS, false);
        let work = fake.dir.clone();
        let job = Job::shell(Path::new("/opt/sbx"), &sandbox("codex-pail", &work));
        assert_eq!(
            open_with(&fake.cli(), &job, TIMEOUT),
            Ok("session:new".into())
        );
        assert_eq!(
            fake.calls()[1],
            format!(
                "new|--cwd|{}|--window|codex-pail shell|--json|codex-pail|--|/opt/sbx|exec|-it|--|codex-pail|bash|-l|",
                work.display()
            )
        );
    }

    #[test]
    fn a_job_kept_open_keeps_its_tab() {
        let fake = Fake::new("keep", NO_SESSIONS, false);
        let job = Job {
            title: "Sign in to OpenAI".into(),
            window: None,
            purpose: "sign in".into(),
            cwd: None,
            argv: vec![
                "/opt/sbx".into(),
                "secret".into(),
                "set".into(),
                "openai".into(),
                "--oauth".into(),
            ],
            keep_open: true,
        };
        assert_eq!(
            open_with(&fake.cli(), &job, TIMEOUT),
            Ok("session:new".into())
        );
        let home = std::env::var("HOME").unwrap();
        assert_eq!(
            fake.calls()[1],
            format!(
                "new|--cwd|{home}|--window|Sign in to OpenAI|--json|--keep-open|Sign in to OpenAI|--|/opt/sbx|secret|set|openai|--oauth|"
            )
        );
    }

    #[test]
    fn a_refused_switch_still_opens_the_session() {
        let fake = Fake::new("no-remote", NO_SESSIONS, true);
        assert_eq!(
            agent_with(
                &fake.cli(),
                Path::new("/opt/sbx"),
                &sandbox("codex-pail", &fake.dir),
                TIMEOUT
            ),
            Ok("session:new".into())
        );
        assert_eq!(fake.calls().len(), 4);
    }

    #[test]
    fn a_missing_workspace_starts_at_home() {
        let fake = Fake::new("gone", NO_SESSIONS, false);
        let home = std::env::var("HOME").unwrap();
        agent_with(
            &fake.cli(),
            Path::new("/opt/sbx"),
            &sandbox("codex-gone", Path::new("/nowhere/at/all")),
            TIMEOUT,
        )
        .unwrap();
        assert!(
            fake.calls()[1].starts_with(&format!("new|--cwd|{home}|")),
            "{}",
            fake.calls()[1]
        );
    }

    #[test]
    fn what_rex_said_comes_back_when_it_fails() {
        let dir = std::env::temp_dir().join(format!("pail test {}-rex-fails", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let cli = dir.join("rex");
        std::fs::write(
            &cli,
            "#!/bin/sh\necho 'error: can'\\''t reach the Rex server' >&2\nexit 1\n",
        )
        .unwrap();
        std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(
            agent_with(&cli, Path::new("/opt/sbx"), &sandbox("x1", &dir), TIMEOUT),
            Err("error: can't reach the Rex server".into())
        );
        std::fs::write(&cli, "#!/bin/sh\necho 'not json'\n").unwrap();
        let message =
            agent_with(&cli, Path::new("/opt/sbx"), &sandbox("x1", &dir), TIMEOUT).unwrap_err();
        assert!(
            message.starts_with("`rex ls --json` printed something Pail doesn't understand"),
            "{message}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stopped_sandboxs_session_closes_once_its_tabs_have() {
        let fake = Fake::new("close", NO_SESSIONS, false);
        fake.tabs_for(2);
        assert_eq!(
            close_with(&fake.cli(), "session:mine", TIMEOUT, Duration::from_secs(5)),
            Ok(())
        );
        let ls = "window|ls|--session|session:mine|--json|";
        assert_eq!(
            fake.calls(),
            [ls, ls, ls, "kill|session:mine|"],
            "waits for its tabs to close, by the session's ID"
        );
    }

    #[test]
    fn a_session_with_a_tab_still_open_stays() {
        let fake = Fake::new("keep-tab", NO_SESSIONS, false);
        fake.tabs_for(1000);
        assert_eq!(
            close_with(
                &fake.cli(),
                "session:mine",
                TIMEOUT,
                Duration::from_millis(300)
            ),
            Ok(())
        );
        assert!(
            !fake.calls().iter().any(|c| c.starts_with("kill")),
            "{:?}",
            fake.calls()
        );
    }

    #[test]
    fn finds_rex_only_with_its_command_line_tool() {
        // Whatever this Mac has installed, a found Rex always has its tool.
        if let Some(rex) = find() {
            assert!(rex.cli.is_file() && rex.cli.starts_with(&rex.app));
        }
    }
}
