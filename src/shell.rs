//! Quoting for text Pail shows as, or writes into, shell commands.

/// `arg` as it would be typed in a shell: as is when it's plain, otherwise in single quotes, with
/// any single quote inside closed, escaped and reopened.
pub fn quoted(arg: &str) -> String {
    let plain = !arg.is_empty() && arg.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:@%+=,~".contains(c));
    if plain { arg.to_owned() } else { format!("'{}'", arg.replace('\'', r"'\''")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_only_what_needs_it() {
        assert_eq!(quoted("codex-pail"), "codex-pail");
        assert_eq!(quoted("/Users/dev/My Website"), "'/Users/dev/My Website'");
        assert_eq!(quoted("it's"), r"'it'\''s'");
        assert_eq!(quoted("$(rm -rf ~)"), "'$(rm -rf ~)'");
        assert_eq!(quoted(""), "''");
    }
}
