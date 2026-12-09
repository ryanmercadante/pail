//! Running a command-line tool (`sbx`, `rex`) with a deadline and reading what it said. Everything
//! here blocks, so the app calls it from a background task.

use std::ffi::OsStr;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How much of a failed command's output Pail shows: the end, where the error usually is.
pub const FAILURE_LINES: usize = 12;

/// Runs `program` with each argument passed as is, never through a shell, so spaces and
/// punctuation in names and paths need no quoting. It gets no input, and one that hasn't
/// finished within `timeout` is killed.
pub fn output<A: AsRef<OsStr>>(program: &Path, args: &[A], timeout: Duration) -> io::Result<Output> {
    output_with(program, args, None, timeout)
}

/// [`output`], with `input` written to the command's standard input, so a secret never appears
/// among its arguments, where other processes could read it.
pub fn output_with<A: AsRef<OsStr>>(program: &Path, args: &[A], input: Option<Vec<u8>>, timeout: Duration) -> io::Result<Output> {
    let stdin = if input.is_some() { Stdio::piped() } else { Stdio::null() };
    let mut child = Command::new(program).args(args)
        .stdin(stdin).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    if let (Some(input), Some(mut pipe)) = (input, child.stdin.take()) {
        // On a thread of its own, so a command that doesn't read can't block Pail; the pipe
        // closes when the thread is done, which ends the input.
        std::thread::spawn(move || {
            let _ = pipe.write_all(&input);
        });
    }
    // Read both pipes as they fill, so a chatty command can't block on a full one.
    let (stdout, stderr) = (drain(child.stdout.take()), drain(child.stderr.take()));
    let deadline = Instant::now() + timeout;
    let status = loop {
        if let Some(status) = child.try_wait()? { break status }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(io::ErrorKind::TimedOut, format!("{} didn't finish within {} seconds.", described(program, args), timeout.as_secs_f32())));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // Something the command started, such as a daemon, can keep the pipes open after it exits.
    // What the command wrote is in the pipes by now, so the readers get a moment for it, not until
    // the pipes close.
    let until = Instant::now() + AFTER_EXIT;
    Ok(Output { status, stdout: stdout.take(until), stderr: stderr.take(until) })
}

/// How long the pipes' readers get, once the command has exited, to read what it left in them.
const AFTER_EXIT: Duration = Duration::from_millis(250);

/// `sbx ls` for `sbx --no-input ls --json`: the tool's name and its first argument that isn't a flag.
fn described<A: AsRef<OsStr>>(program: &Path, args: &[A]) -> String {
    let name = program.file_name().unwrap_or(program.as_os_str()).to_string_lossy();
    match args.iter().map(|a| a.as_ref().to_string_lossy()).find(|a| !a.starts_with('-')) {
        Some(verb) => format!("{name} {verb}"),
        None => name.into_owned(),
    }
}

/// A pipe read on a thread of its own, keeping what's arrived so far.
struct Drain {
    bytes: Arc<Mutex<Vec<u8>>>,
    /// Hangs up when the pipe has closed.
    closed: Receiver<()>,
}

impl Drain {
    /// What was read by the time the pipe closed, or by `until` if it's still open then.
    fn take(self, until: Instant) -> Vec<u8> {
        let _ = self.closed.recv_timeout(until.saturating_duration_since(Instant::now()));
        std::mem::take(&mut *self.bytes.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> Drain {
    let (bytes, (done, closed)) = (Arc::new(Mutex::new(Vec::new())), mpsc::channel::<()>());
    if let Some(mut pipe) = pipe {
        let bytes = bytes.clone();
        std::thread::spawn(move || {
            let _done = done;
            let mut chunk = [0; 8192];
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => bytes.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(&chunk[..n]),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        });
    }
    Drain { bytes, closed }
}

/// What a failed command said, preferring its error output, cut to its last few lines.
pub fn failure(program: &Path, out: &Output) -> String {
    let said = |bytes: &[u8]| Some(String::from_utf8_lossy(bytes).trim().to_owned()).filter(|s| !s.is_empty());
    let name = program.file_name().unwrap_or(program.as_os_str()).to_string_lossy();
    last_lines(said(&out.stderr).or_else(|| said(&out.stdout)).unwrap_or_else(|| format!("{name} {}", out.status)))
}

/// The last [`FAILURE_LINES`] lines of `text`, marked when cut.
pub fn last_lines(text: String) -> String {
    let lines: Vec<&str> = text.lines().collect();
    match lines.len().checked_sub(FAILURE_LINES) {
        Some(cut) if cut > 0 => format!("…\n{}", lines[cut..].join("\n")),
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn script(test: &str, body: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("pail test {}-process-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tool");
        std::fs::write(&path, body).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        (dir, path)
    }

    #[test]
    fn what_a_command_said_isnt_lost_when_something_it_started_keeps_the_pipes_open() {
        // Like sbx starting its daemon: the daemon inherits stdout and outlives the command.
        let (dir, tool) = script("daemon", "#!/bin/sh\necho '[{\"name\":\"a\"}]'\nsleep 5 &\nexit 0\n");
        let started = Instant::now();
        let out = output(&tool, &[] as &[&str], Duration::from_secs(10)).unwrap();
        assert_eq!(String::from_utf8(out.stdout).unwrap(), "[{\"name\":\"a\"}]\n");
        assert!(started.elapsed() < Duration::from_secs(2), "didn't wait for the daemon: {:?}", started.elapsed());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reads_more_than_a_pipe_holds() {
        let (dir, tool) = script("big", "#!/bin/sh\nhead -c 300000 /dev/zero | tr '\\0' x\n");
        let out = output(&tool, &[] as &[&str], Duration::from_secs(10)).unwrap();
        assert_eq!(out.stdout.len(), 300_000);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
