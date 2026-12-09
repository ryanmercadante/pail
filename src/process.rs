//! Running a command-line tool (`sbx`, `rex`) with a deadline and reading what it said. Everything
//! here blocks, so the app calls it from a background task.

use std::ffi::OsStr;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc::{self, Receiver};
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
    // Something the command started can keep the pipes open after it exits; don't wait past the
    // deadline.
    let rest = deadline.saturating_duration_since(Instant::now()).max(Duration::from_millis(100));
    let read = |rx: Receiver<Vec<u8>>| rx.recv_timeout(rest).unwrap_or_default();
    Ok(Output { status, stdout: read(stdout), stderr: read(stderr) })
}

/// `sbx ls` for `sbx --no-input ls --json`: the tool's name and its first argument that isn't a flag.
fn described<A: AsRef<OsStr>>(program: &Path, args: &[A]) -> String {
    let name = program.file_name().unwrap_or(program.as_os_str()).to_string_lossy();
    match args.iter().map(|a| a.as_ref().to_string_lossy()).find(|a| !a.starts_with('-')) {
        Some(verb) => format!("{name} {verb}"),
        None => name.into_owned(),
    }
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
