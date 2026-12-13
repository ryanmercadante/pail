//! Checking an env file before `sbx create --env-file` reads it. sbx reads one as Docker does
//! (`docker run --env-file`): a `NAME=value` per line, the value taken as is, quotes and `#`
//! included, comment lines starting with `#`, and a bare `NAME` taking its value from sbx's own
//! environment. Some of sbx's errors repeat the line they stopped at, and a line can hold a
//! secret, so Pail checks the file first, and says what's wrong by line number alone. It keeps
//! the variables' names, to show what the file sets, and never their values: the file's bytes are
//! wiped once checked. A name has to be one a shell could set, since a line that isn't NAME=value,
//! like a pasted URL or token, would otherwise be shown as a name.

use std::io::Read;
use std::path::Path;

use zeroize::Zeroizing;

/// What a file sets, as far as Pail shows it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    /// The names `NAME=value` lines set, each once, in the order they first appear.
    pub names: Vec<String>,
    /// Lines with a name and no `=`, whose value sbx takes from its environment, which is Pail's.
    pub bare: usize,
}

impl Summary {
    /// What the file sets, for under its path: `Sets API_URL, DEBUG and 3 more.`
    pub fn describe(&self) -> String {
        const SHOWN: usize = 4;
        let mut said = match self.names.as_slice() {
            [] => "Sets no NAME=value lines.".to_owned(),
            [one] => format!("Sets {one}."),
            names if names.len() <= SHOWN => {
                let (last, rest) = names.split_last().expect("more than one");
                format!("Sets {} and {last}.", rest.join(", "))
            }
            names => format!(
                "Sets {} and {} more.",
                names[..SHOWN].join(", "),
                names.len() - SHOWN
            ),
        };
        match self.bare {
            0 => {}
            1 => said.push_str(" 1 line has no =, so sbx takes its value from Pail's environment."),
            n => said.push_str(&format!(
                " {n} lines have no =, so sbx takes their values from Pail's environment."
            )),
        }
        said
    }
}

/// Bigger than any env file, and more than Pail should hold in memory to check one.
const MAX_BYTES: u64 = 1024 * 1024;

/// The longest line sbx reads: Go's `bufio.Scanner` gives up past 64 KiB.
const MAX_LINE: usize = 64 * 1024;

/// Reads and checks the env file at `path`: what it sets, or what sbx would refuse in it.
pub fn check(path: &Path) -> Result<Summary, String> {
    // Looked at before it's opened: opening a named pipe waits for a writer, maybe for good.
    let meta = std::fs::metadata(path).map_err(unreadable)?;
    if meta.is_dir() {
        return Err("It's a folder, not a file.".into());
    }
    if !meta.is_file() {
        return Err("It isn't a plain file, like a pipe or a device.".into());
    }
    let file = std::fs::File::open(path).map_err(unreadable)?;
    let size = file.metadata().map(|m| m.len()).unwrap_or(0);
    if size > MAX_BYTES {
        return Err("It's over 1 MB, too big for an env file.".into());
    }
    let mut bytes = Zeroizing::new(Vec::with_capacity(size as usize));
    file.take(MAX_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(unreadable)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err("It's over 1 MB, too big for an env file.".into());
    }
    check_bytes(&bytes)
}

/// Why a file couldn't be read, in words, for the form.
fn unreadable(e: std::io::Error) -> String {
    match e.kind() {
        std::io::ErrorKind::NotFound => "It isn't there anymore.".into(),
        std::io::ErrorKind::PermissionDenied => "Pail isn't allowed to read it.".into(),
        std::io::ErrorKind::IsADirectory => "It's a folder, not a file.".into(),
        _ => format!("Pail can't read it: {}.", e.kind()),
    }
}

/// [`check`] for the file's contents, following docker/cli's `parseKeyValueFile`, which sbx uses.
fn check_bytes(bytes: &[u8]) -> Result<Summary, String> {
    let mut summary = Summary::default();
    let mut seen = std::collections::HashSet::new();
    // Go's line scanner: split at `\n`, drop a `\r` before it, and no empty last line.
    let mut lines: Vec<&[u8]> = bytes.split(|&b| b == b'\n').collect();
    if lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    for (i, raw) in lines.into_iter().enumerate() {
        let n = i + 1;
        let raw = raw.strip_suffix(b"\r").unwrap_or(raw);
        if raw.len() > MAX_LINE {
            return Err(format!("Line {n} is longer than sbx reads (64 KB)."));
        }
        let Ok(line) = std::str::from_utf8(raw) else {
            return Err(format!("Line {n} isn't UTF-8 text."));
        };
        let line = if n == 1 {
            line.strip_prefix('\u{feff}').unwrap_or(line)
        } else {
            line
        };
        let line = line.trim_start();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (name, has_value) = match line.split_once('=') {
            Some((name, _)) => (name, true),
            None => (line, false),
        };
        let name = name.trim_start_matches([' ', '\t']);
        if name.contains([' ', '\t']) {
            return Err(format!(
                "Line {n} has a space in its name. Each line is NAME=value, without export."
            ));
        }
        if name.is_empty() {
            return Err(format!("Line {n} has no name before its =."));
        }
        // sbx takes any name without a space, but a name that isn't one a shell could set is a
        // line that isn't NAME=value at all, like a pasted URL or token, and Pail shows names.
        if !is_variable_name(name) {
            return Err(format!(
                "Line {n} isn't NAME=value. A name is letters, digits and _, starting with a letter or _."
            ));
        }
        if !has_value {
            summary.bare += 1;
        } else if seen.insert(name) {
            summary.names.push(name.to_owned());
        }
    }
    Ok(summary)
}

/// A name as a shell writes one: letters, digits and `_`, not starting with a digit.
fn is_variable_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(s: &str) -> Vec<String> {
        check_bytes(s.as_bytes()).unwrap().names
    }

    /// As sbx v0.56.0 read the same files: each passed, or refused, in the sandbox.
    #[test]
    fn reads_names_as_sbx_does() {
        assert_eq!(
            names(
                "# a comment\nPLAIN=hello\nSPACED=hello world\nDQ=\"double quoted\"\nEMPTY=\nHASH=a#b\nINLINE=value # trailing comment\n"
            ),
            ["PLAIN", "SPACED", "DQ", "EMPTY", "HASH", "INLINE"]
        );
        // Leading whitespace, an indented comment, CRLF, a name set twice, no last newline.
        let got = check_bytes(b"  LEAD=x\n\t# indented\nBARE\r\nCRLF=yes\r\nDUP=first\nDUP=second")
            .unwrap();
        assert_eq!(got.names, ["LEAD", "CRLF", "DUP"]);
        assert_eq!(got.bare, 1);
        assert_eq!(names("\u{feff}BOM=1\n"), ["BOM"]);
        assert_eq!(check_bytes(b"").unwrap(), Summary::default());
    }

    const NOT_NAME_VALUE: &str =
        "Line 1 isn't NAME=value. A name is letters, digits and _, starting with a letter or _.";

    /// Each as sbx v0.56.0 refused it, or as Pail does since it shows names, said by line number,
    /// never with the line.
    #[test]
    fn says_what_sbx_would_refuse_without_repeating_the_line() {
        for (file, said) in [
            (
                "OK=1\nexport EXPORTED=yes\n",
                "Line 2 has a space in its name. Each line is NAME=value, without export.",
            ),
            (
                "BAD KEY=sk-secret\n",
                "Line 1 has a space in its name. Each line is NAME=value, without export.",
            ),
            ("=sk-secret\n", "Line 1 has no name before its =."),
            // A pasted URL or token isn't a name, and would be shown as one.
            (
                "postgres://admin:sk-secret@db/app?sslmode=require\n",
                NOT_NAME_VALUE,
            ),
            ("c2stc2VjcmV0sk-secret==\n", NOT_NAME_VALUE),
            ("sk-secret\n", NOT_NAME_VALUE),
            ("1PASSWORD=sk-secret\n", NOT_NAME_VALUE),
        ] {
            let got = check_bytes(file.as_bytes()).unwrap_err();
            assert_eq!(got, said);
            assert!(!got.contains("sk-secret"));
        }
        assert_eq!(
            check_bytes(b"K=secretvalue\n\x00\xff\n").unwrap_err(),
            "Line 2 isn't UTF-8 text."
        );
        let long = format!("K={}\n", "x".repeat(MAX_LINE));
        assert_eq!(
            check_bytes(long.as_bytes()).unwrap_err(),
            "Line 1 is longer than sbx reads (64 KB)."
        );
    }

    #[test]
    fn says_what_a_file_sets() {
        let summary = |names: &[&str], bare| Summary {
            names: names.iter().map(|n| n.to_string()).collect(),
            bare,
        };
        assert_eq!(summary(&["A"], 0).describe(), "Sets A.");
        assert_eq!(summary(&["A", "B", "C"], 0).describe(), "Sets A, B and C.");
        assert_eq!(
            summary(&["A", "B", "C", "D", "E", "F"], 0).describe(),
            "Sets A, B, C, D and 2 more."
        );
        assert_eq!(
            summary(&[], 2).describe(),
            "Sets no NAME=value lines. 2 lines have no =, so sbx takes their values from Pail's environment."
        );
    }

    #[test]
    fn reads_a_file_and_refuses_one_too_big_or_missing() {
        let dir = std::env::temp_dir().join(format!("pail test {}-env", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(".env");
        std::fs::write(&file, "A=1\nB=2\n").unwrap();
        assert_eq!(check(&file).unwrap().names, ["A", "B"]);
        std::fs::write(&file, vec![b'#'; MAX_BYTES as usize + 1]).unwrap();
        assert_eq!(
            check(&file).unwrap_err(),
            "It's over 1 MB, too big for an env file."
        );
        assert_eq!(
            check(&dir.join("gone.env")).unwrap_err(),
            "It isn't there anymore."
        );
        assert_eq!(check(&dir).unwrap_err(), "It's a folder, not a file.");
        // Never opened, which would wait for something to write to it.
        let fifo = dir.join("pipe.env");
        let made = std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap();
        assert!(made.success());
        assert_eq!(
            check(&fifo).unwrap_err(),
            "It isn't a plain file, like a pipe or a device."
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
