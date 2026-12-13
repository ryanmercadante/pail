//! Running a command-line tool (`sbx`, `rex`) with a deadline and reading what it said. Everything
//! here blocks, so the app calls it from a background task.

use std::ffi::OsStr;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use zeroize::Zeroizing;

/// How much of a failed command's output Pail shows: the end, where the error usually is.
pub const FAILURE_LINES: usize = 12;

/// The most Pail keeps of what a command writes to each of its outputs: far more than `sbx ls`
/// prints for hundreds of sandboxes, and little enough that a command printing without end can't
/// run Pail out of memory. Past it, only the latest bytes are kept, where an error usually is.
pub const MAX_OUTPUT: usize = 4 << 20;

/// Runs `program` with each argument passed as is, never through a shell, so spaces and
/// punctuation in names and paths need no quoting. It gets no input, and one that hasn't
/// finished within `timeout` is killed.
pub fn output<A: AsRef<OsStr>>(
    program: &Path,
    args: &[A],
    timeout: Duration,
) -> io::Result<Output> {
    output_with(program, args, None, timeout)
}

/// [`output`], with `input` written to the command's standard input, so a secret never appears
/// among its arguments, where other processes could read it. The input is wiped once written.
///
/// Fails when the command's standard output is more than [`MAX_OUTPUT`], as cut short it can't
/// be read; its error output just keeps its end.
pub fn output_with<A: AsRef<OsStr>>(
    program: &Path,
    args: &[A],
    input: Option<Zeroizing<Vec<u8>>>,
    timeout: Duration,
) -> io::Result<Output> {
    let stdin = if input.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    };
    let mut child = Command::new(program)
        .args(args)
        .stdin(stdin)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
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
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!(
                    "{} didn't finish within {} seconds.",
                    described(program, args),
                    timeout.as_secs_f32()
                ),
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // Something the command started, such as a daemon, can keep the pipes open after it exits.
    // What the command wrote is in the pipes by now, so the readers get a moment for it, not until
    // the pipes close.
    let until = Instant::now() + AFTER_EXIT;
    let ((stdout, cut), (stderr, _)) = (stdout.take(until), stderr.take(until));
    if cut {
        return Err(io::Error::other(format!(
            "{} printed more than {} MB, more than Pail reads.",
            described(program, args),
            MAX_OUTPUT >> 20
        )));
    }
    Ok(Output {
        status,
        stdout,
        stderr,
    })
}

/// How long the pipes' readers get, once the command has exited, to read what it left in them.
const AFTER_EXIT: Duration = Duration::from_millis(250);

/// `sbx ls` for `sbx --no-input ls --json`: the tool's name and its first argument that isn't a flag.
fn described<A: AsRef<OsStr>>(program: &Path, args: &[A]) -> String {
    let name = program
        .file_name()
        .unwrap_or(program.as_os_str())
        .to_string_lossy();
    match args
        .iter()
        .map(|a| a.as_ref().to_string_lossy())
        .find(|a| !a.starts_with('-'))
    {
        Some(verb) => format!("{name} {verb}"),
        None => name.into_owned(),
    }
}

/// A pipe read on a thread of its own, keeping the latest [`MAX_OUTPUT`] bytes that have arrived.
struct Drain {
    kept: Arc<Mutex<Kept>>,
    /// Hangs up when the pipe has closed.
    closed: Receiver<()>,
}

/// What a pipe has said so far, and whether some of it was let go.
#[derive(Default)]
struct Kept {
    bytes: Vec<u8>,
    cut: bool,
}

impl Kept {
    /// Adds `chunk`, letting go of the oldest bytes past twice the limit, so it's cut in big steps
    /// rather than on every read.
    fn add(&mut self, chunk: &[u8], max: usize) {
        self.bytes.extend_from_slice(chunk);
        if self.bytes.len() > 2 * max {
            self.trim(max)
        }
    }

    fn trim(&mut self, max: usize) {
        if let Some(over) = self.bytes.len().checked_sub(max).filter(|&n| n > 0) {
            self.bytes.drain(..over);
            self.cut = true;
        }
    }
}

impl Drain {
    /// What was read by the time the pipe closed, or by `until` if it's still open then, and
    /// whether it was more than [`MAX_OUTPUT`], of which this is the end.
    fn take(self, until: Instant) -> (Vec<u8>, bool) {
        let _ = self
            .closed
            .recv_timeout(until.saturating_duration_since(Instant::now()));
        let mut kept = std::mem::take(&mut *self.kept.lock().unwrap_or_else(|e| e.into_inner()));
        kept.trim(MAX_OUTPUT);
        (kept.bytes, kept.cut)
    }
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> Drain {
    let (kept, (done, closed)) = (Arc::new(Mutex::new(Kept::default())), mpsc::channel::<()>());
    if let Some(mut pipe) = pipe {
        let kept = kept.clone();
        std::thread::spawn(move || {
            let _done = done;
            let mut chunk = [0; 8192];
            // Reads to the end even past the limit, so the command never blocks on a full pipe.
            loop {
                match pipe.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => kept
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .add(&chunk[..n], MAX_OUTPUT),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => break,
                }
            }
        });
    }
    Drain { kept, closed }
}

/// Why a command couldn't be run or read. A timeout or too much output says so on its own, naming
/// the command; anything else is from starting it.
pub fn not_run(program: &Path, e: io::Error) -> String {
    match e.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::Other => e.to_string(),
        _ => format!("Couldn't run {}: {e}", program.display()),
    }
}

/// What a failed command said, preferring its error output, cut to its last few lines.
pub fn failure(program: &Path, out: &Output) -> String {
    let said = |bytes: &[u8]| {
        Some(String::from_utf8_lossy(bytes).trim().to_owned()).filter(|s| !s.is_empty())
    };
    let name = program
        .file_name()
        .unwrap_or(program.as_os_str())
        .to_string_lossy();
    last_lines(
        said(&out.stderr)
            .or_else(|| said(&out.stdout))
            .unwrap_or_else(|| format!("{name} {}", out.status)),
    )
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
        let dir =
            std::env::temp_dir().join(format!("pail test {}-process-{test}", std::process::id()));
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
        let (dir, tool) = script(
            "daemon",
            "#!/bin/sh\necho '[{\"name\":\"a\"}]'\nsleep 5 &\nexit 0\n",
        );
        let started = Instant::now();
        let out = output(&tool, &[] as &[&str], Duration::from_secs(10)).unwrap();
        assert_eq!(
            String::from_utf8(out.stdout).unwrap(),
            "[{\"name\":\"a\"}]\n"
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "didn't wait for the daemon: {:?}",
            started.elapsed()
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn output_past_the_limit_fails_and_error_output_keeps_its_end() {
        let bytes = MAX_OUTPUT * 3;
        let (dir, chatty) = script(
            "chatty",
            &format!("#!/bin/sh\nhead -c {bytes} /dev/zero | tr '\\0' x\necho done\n"),
        );
        let e = output(&chatty, &["ls"], Duration::from_secs(30)).unwrap_err();
        assert_eq!(
            e.to_string(),
            format!(
                "tool ls printed more than {} MB, more than Pail reads.",
                MAX_OUTPUT >> 20
            )
        );
        let (dir2, loud) = script(
            "loud",
            &format!(
                "#!/bin/sh\nhead -c {bytes} /dev/zero | tr '\\0' x >&2\necho >&2\necho 'error: the end' >&2\nexit 1\n"
            ),
        );
        let out = output(&loud, &[] as &[&str], Duration::from_secs(30)).unwrap();
        assert_eq!(out.stderr.len(), MAX_OUTPUT);
        assert!(out.stderr.ends_with(b"x\nerror: the end\n"));
        assert_eq!(failure(&loud, &out).lines().last(), Some("error: the end"));
        let _ = (
            std::fs::remove_dir_all(&dir),
            std::fs::remove_dir_all(&dir2),
        );
    }

    #[test]
    fn keeps_the_latest_bytes_in_big_steps() {
        let mut kept = Kept::default();
        kept.add(b"abcd", 2);
        assert_eq!(
            (kept.bytes.as_slice(), kept.cut),
            (&b"abcd"[..], false),
            "up to twice the limit is kept for now"
        );
        kept.add(b"e", 2);
        assert_eq!((kept.bytes.as_slice(), kept.cut), (&b"de"[..], true));
        kept.trim(2);
        assert_eq!(kept.bytes, b"de");
    }

    #[test]
    fn reads_more_than_a_pipe_holds() {
        let (dir, tool) = script("big", "#!/bin/sh\nhead -c 300000 /dev/zero | tr '\\0' x\n");
        let out = output(&tool, &[] as &[&str], Duration::from_secs(10)).unwrap();
        assert_eq!(out.stdout.len(), 300_000);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
