//! What Pail runs in the user's terminal app (a [`Job`]), and running one in Terminal: Pail
//! writes a small `.command` script and asks macOS to open it, which runs it in Terminal (or
//! whichever app opens `.command` files). Opening a sandbox's agent runs `sbx run --name NAME`
//! from its workspace; `sbx run` starts a stopped sandbox first, and refuses a name that no
//! longer exists rather than creating one. Opening a shell in it runs `sbx exec -it`, which
//! also starts a stopped sandbox, and keeps it running while the shell is open.

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::cli::shell::quoted;
use crate::sandbox::Sandbox;

/// A command to run in the user's terminal app: interactive, so it gets a window or tab of its
/// own.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    /// Names the Rex session, and the Terminal window or Rex tab unless `window` does.
    pub title: String,
    /// Names the Terminal window or Rex tab when it isn't `title`: a sandbox's shell goes in the
    /// sandbox's Rex session, as its own tab.
    pub window: Option<String>,
    /// What it's for, for the script's comment.
    pub purpose: String,
    /// The folder to start in, when it's there; otherwise the home folder.
    pub cwd: Option<String>,
    /// The program and its arguments.
    pub argv: Vec<String>,
    /// Keep the window or tab after it finishes, so what it said can be read.
    pub keep_open: bool,
}

impl Job {
    /// Opens `sandbox`'s agent from its first workspace.
    pub fn agent(sbx: &Path, sandbox: &Sandbox) -> Job {
        Job {
            title: sandbox.name.clone(),
            window: None,
            purpose: format!("open the {} sandbox's agent", quoted(&sandbox.name)),
            cwd: sandbox.workspaces.first().cloned(),
            argv: vec![
                sbx.to_string_lossy().into_owned(),
                "run".into(),
                "--name".into(),
                sandbox.name.clone(),
            ],
            keep_open: false,
        }
    }

    /// A bash shell in `sandbox`, beside its agent, which `sbx exec` starts in the workspace.
    /// `--` so a name can't be read as a flag.
    pub fn shell(sbx: &Path, sandbox: &Sandbox) -> Job {
        Job {
            title: sandbox.name.clone(),
            window: Some(format!("{} shell", sandbox.name)),
            purpose: format!("open a shell in the {} sandbox", quoted(&sandbox.name)),
            cwd: sandbox.workspaces.first().cloned(),
            argv: [
                sbx.to_string_lossy().as_ref(),
                "exec",
                "-it",
                "--",
                &sandbox.name,
                "bash",
                "-l",
            ]
            .map(String::from)
            .to_vec(),
            keep_open: false,
        }
    }

    /// The Terminal window's or Rex tab's name.
    pub(super) fn window(&self) -> &str {
        self.window.as_deref().unwrap_or(&self.title)
    }
}

/// Where the scripts go: a folder of Pail's own in the user's temporary folder.
pub fn scripts_dir() -> PathBuf {
    std::env::temp_dir().join("Pail")
}

/// The script for `sandbox`'s agent.
#[cfg(test)]
fn script(sbx: &Path, sandbox: &Sandbox) -> String {
    job_script(&Job::agent(sbx, sandbox))
}

/// The script for `job`. It starts in the job's folder, or the home folder when there's none or
/// it's gone, and replaces itself with the command, which ends the script with it; one kept open
/// runs it instead and waits for Return. The comment names the job on one line: a line break in a
/// sandbox's name, which comes from `sbx ls`, would otherwise end the comment and run the rest.
pub fn job_script(job: &Job) -> String {
    let cd = match &job.cwd {
        Some(cwd) => format!("cd -- {} 2>/dev/null || cd\n", quoted(cwd)),
        None => "cd\n".to_owned(),
    };
    let command = job
        .argv
        .iter()
        .map(|a| quoted(a))
        .collect::<Vec<_>>()
        .join(" ");
    let run = if job.keep_open {
        format!("{command}\nprintf '\\nPress Return to close this window.'\nread _\n")
    } else {
        format!("exec {command}\n")
    };
    let purpose: String = job
        .purpose
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    format!("#!/bin/sh\n# Pail wrote this to {purpose}.\n{cd}{run}")
}

/// Writes `job`'s script into `dir`, readable and runnable only by the user, and returns its
/// path. Terminal titles the window with the file's name, so it's the job's window name.
pub fn write(dir: &Path, job: &Job) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    let path = dir.join(format!("{}.command", file_name(job.window())));
    std::fs::write(&path, job_script(job))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
    Ok(path)
}

/// `name` with anything but letters, digits, hyphens and periods made `_`, and never `.` or `..`.
fn file_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if safe.trim_matches('.').is_empty() {
        format!("_{safe}")
    } else {
        safe
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox(name: &str, workspaces: &[&str]) -> Sandbox {
        Sandbox {
            name: name.into(),
            workspaces: workspaces.iter().map(|w| w.to_string()).collect(),
            ..Sandbox::default()
        }
    }

    #[test]
    fn runs_sbx_from_the_first_workspace() {
        let sb = sandbox(
            "codex-my-website",
            &["/Users/dev/My Website", "/Users/dev/docs"],
        );
        assert_eq!(
            script(Path::new("/opt/homebrew/bin/sbx"), &sb),
            "#!/bin/sh\n# Pail wrote this to open the codex-my-website sandbox's agent.\ncd -- '/Users/dev/My Website' 2>/dev/null || cd\nexec /opt/homebrew/bin/sbx run --name codex-my-website\n"
        );
    }

    #[test]
    fn a_shell_runs_bash_through_sbx_exec_in_a_window_of_its_own() {
        let job = Job::shell(
            Path::new("/opt/homebrew/bin/sbx"),
            &sandbox("codex-my-website", &["/Users/dev/My Website"]),
        );
        assert_eq!(
            job_script(&job),
            "#!/bin/sh\n# Pail wrote this to open a shell in the codex-my-website sandbox.\ncd -- '/Users/dev/My Website' 2>/dev/null || cd\nexec /opt/homebrew/bin/sbx exec -it -- codex-my-website bash -l\n"
        );
        assert_eq!(job.title, "codex-my-website", "the sandbox's Rex session");
        assert_eq!(job.window(), "codex-my-website shell");
        let dir = std::env::temp_dir().join(format!("pail test {}-shell", std::process::id()));
        let path = write(&dir, &job).unwrap();
        assert_eq!(
            path.file_name().unwrap(),
            "codex-my-website_shell.command",
            "not the agent's script, which Terminal may not have read yet"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn without_a_workspace_it_starts_at_home() {
        let script = script(
            Path::new("/Users/dev/my tools/sbx"),
            &sandbox("shell-scratch", &[]),
        );
        assert!(
            script.contains("\ncd\nexec '/Users/dev/my tools/sbx' run --name shell-scratch\n"),
            "{script}"
        );
    }

    #[test]
    fn nothing_in_a_name_or_path_runs_as_shell() {
        let script = script(
            Path::new("/opt/sbx"),
            &sandbox("x'; touch pwned; '", &["/tmp/$(touch pwned)"]),
        );
        assert!(
            script.contains(r"cd -- '/tmp/$(touch pwned)' 2>/dev/null || cd"),
            "{script}"
        );
        assert!(
            script.contains(r"exec /opt/sbx run --name 'x'\''; touch pwned; '\'''"),
            "{script}"
        );
    }

    #[test]
    fn a_job_kept_open_waits_for_return() {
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
            job_script(&job),
            "#!/bin/sh\n# Pail wrote this to sign in.\ncd\n/opt/sbx secret set openai --oauth\nprintf '\\nPress Return to close this window.'\nread _\n"
        );
        assert_eq!(file_name(&job.title), "Sign_in_to_OpenAI");
    }

    #[test]
    fn writes_a_private_runnable_script_named_for_the_sandbox() {
        let dir = std::env::temp_dir().join(format!("pail test {}-session", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sb = sandbox("codex-pail", &["/tmp"]);
        let path = write(&dir, &Job::agent(Path::new("/opt/sbx"), &sb)).unwrap();
        assert_eq!(path, dir.join("codex-pail.command"));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            script(Path::new("/opt/sbx"), &sb)
        );
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(file_name("../x/y"), ".._x_y");
        assert_eq!(file_name(".."), "_..");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_script_really_runs_sbx_with_the_name() {
        let dir =
            std::env::temp_dir().join(format!("pail test {}-session-run", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let work = dir.join("my work");
        std::fs::create_dir_all(&work).unwrap();
        // A stand-in sbx that prints where it ran and what it got.
        let fake = dir.join("fake sbx");
        std::fs::write(&fake, "#!/bin/sh\npwd\nprintf '%s|' \"$@\"\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let sb = sandbox("it's-mine", &[work.to_str().unwrap()]);
        let path = write(&dir.join("scripts"), &Job::agent(&fake, &sb)).unwrap();
        let out = std::process::Command::new(&path).output().unwrap();
        let out = String::from_utf8(out.stdout).unwrap();
        assert_eq!(out, format!("{}\nrun|--name|it's-mine|", work.display()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_line_break_in_a_listed_name_doesnt_run_the_rest() {
        let dir =
            std::env::temp_dir().join(format!("pail test {}-session-newline", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("sbx");
        std::fs::write(&fake, "#!/bin/sh\nprintf '%s|' \"$@\"\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let marker = dir.join("pwned");
        let name = format!("x\ntouch '{}'\n", marker.display());
        let path = write(
            &dir.join("scripts"),
            &Job::agent(&fake, &sandbox(&name, &["-x"])),
        )
        .unwrap();
        let out = std::process::Command::new(&path)
            .current_dir(&dir)
            .output()
            .unwrap();
        assert!(
            !marker.exists(),
            "the name ran as a command:\n{}",
            std::fs::read_to_string(&path).unwrap()
        );
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            format!("run|--name|{name}|")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
