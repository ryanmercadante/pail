//! Opening a sandbox's agent in Terminal. Pail writes a small `.command` script that runs
//! `sbx run --name NAME` from the sandbox's workspace and asks macOS to open it, which runs it in
//! Terminal (or whichever app opens `.command` files). `sbx run` starts a stopped sandbox first,
//! and refuses a name that no longer exists rather than creating one.

use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::sandbox::Sandbox;
use crate::shell::quoted;

/// Where the scripts go: a folder of Pail's own in the user's temporary folder.
pub fn scripts_dir() -> PathBuf {
    std::env::temp_dir().join("Pail")
}

/// The script for `sandbox`. It starts in the first workspace, or the home folder when there's
/// none or it's gone, and replaces itself with `sbx run`, so the window closes with the session.
pub fn script(sbx: &Path, sandbox: &Sandbox) -> String {
    let cd = match sandbox.workspaces.first() {
        Some(workspace) => format!("cd {} 2>/dev/null || cd\n", quoted(workspace)),
        None => "cd\n".to_owned(),
    };
    format!(
        "#!/bin/sh\n# Pail wrote this to open the {name} sandbox's agent.\n{cd}exec {sbx} run --name {name}\n",
        name = quoted(&sandbox.name),
        sbx = quoted(&sbx.to_string_lossy()),
    )
}

/// Writes `sandbox`'s script into `dir`, readable and runnable only by the user, and returns its
/// path. Terminal titles the window with the file's name, so it's the sandbox's.
pub fn write(dir: &Path, sbx: &Path, sandbox: &Sandbox) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    let path = dir.join(format!("{}.command", file_name(&sandbox.name)));
    std::fs::write(&path, script(sbx, sandbox))?;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o700))?;
    Ok(path)
}

/// `name` with anything but letters, digits, hyphens and periods made `_`, and never `.` or `..`.
fn file_name(name: &str) -> String {
    let safe: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect();
    if safe.trim_matches('.').is_empty() { format!("_{safe}") } else { safe }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox(name: &str, workspaces: &[&str]) -> Sandbox {
        Sandbox { name: name.into(), workspaces: workspaces.iter().map(|w| w.to_string()).collect(), ..Sandbox::default() }
    }

    #[test]
    fn runs_sbx_from_the_first_workspace() {
        let sb = sandbox("codex-my-website", &["/Users/dev/My Website", "/Users/dev/docs"]);
        assert_eq!(script(Path::new("/opt/homebrew/bin/sbx"), &sb),
            "#!/bin/sh\n# Pail wrote this to open the codex-my-website sandbox's agent.\ncd '/Users/dev/My Website' 2>/dev/null || cd\nexec /opt/homebrew/bin/sbx run --name codex-my-website\n");
    }

    #[test]
    fn without_a_workspace_it_starts_at_home() {
        let script = script(Path::new("/Users/dev/my tools/sbx"), &sandbox("shell-scratch", &[]));
        assert!(script.contains("\ncd\nexec '/Users/dev/my tools/sbx' run --name shell-scratch\n"), "{script}");
    }

    #[test]
    fn nothing_in_a_name_or_path_runs_as_shell() {
        let script = script(Path::new("/opt/sbx"), &sandbox("x'; touch pwned; '", &["/tmp/$(touch pwned)"]));
        assert!(script.contains(r"cd '/tmp/$(touch pwned)' 2>/dev/null || cd"), "{script}");
        assert!(script.contains(r"exec /opt/sbx run --name 'x'\''; touch pwned; '\'''"), "{script}");
    }

    #[test]
    fn writes_a_private_runnable_script_named_for_the_sandbox() {
        let dir = std::env::temp_dir().join(format!("pail test {}-session", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let sb = sandbox("codex-pail", &["/tmp"]);
        let path = write(&dir, Path::new("/opt/sbx"), &sb).unwrap();
        assert_eq!(path, dir.join("codex-pail.command"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), script(Path::new("/opt/sbx"), &sb));
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(file_name("../x/y"), ".._x_y");
        assert_eq!(file_name(".."), "_..");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_script_really_runs_sbx_with_the_name() {
        let dir = std::env::temp_dir().join(format!("pail test {}-session-run", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let work = dir.join("my work");
        std::fs::create_dir_all(&work).unwrap();
        // A stand-in sbx that prints where it ran and what it got.
        let fake = dir.join("fake sbx");
        std::fs::write(&fake, "#!/bin/sh\npwd\nprintf '%s|' \"$@\"\n").unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let sb = sandbox("it's-mine", &[work.to_str().unwrap()]);
        let path = write(&dir.join("scripts"), &fake, &sb).unwrap();
        let out = std::process::Command::new(&path).output().unwrap();
        let out = String::from_utf8(out.stdout).unwrap();
        assert_eq!(out, format!("{}\nrun|--name|it's-mine|", work.display()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
