//! Verification shared by the signed archive and the public download, then the tap update.
use crate::{CASK, Release, stable};
use anyhow::{Context, Result, ensure};
use std::{fs, path::Path};
use xshell::{Shell, cmd};

pub fn digest(sh: &Shell, path: &Path) -> Result<String> {
    let result = cmd!(sh, "shasum -a 256 {path}").read()?;
    let sha = result
        .split_whitespace()
        .next()
        .context("Missing SHA-256")?;
    ensure!(
        sha.len() == 64 && sha.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid SHA-256"
    );
    Ok(sha.to_owned())
}

pub fn verify(sh: &Shell, path: &Path, tag: &str) -> Result<()> {
    let dir = tempfile::tempdir()?;
    let folder = dir.path();
    let app = folder.join("Pail.app");
    cmd!(sh, "ditto -xk {path} {folder}").quiet().run()?;
    cmd!(sh, "codesign --verify --strict {app}").quiet().run()?;
    cmd!(sh, "xcrun stapler validate -q {app}").quiet().run()?;
    cmd!(sh, "spctl --assess --type execute {app}")
        .quiet()
        .run()?;
    let actual = cmd!(
        sh,
        "plutil -extract CFBundleShortVersionString raw -o - {app}/Contents/Info.plist"
    )
    .read()?;
    ensure!(
        format!("v{actual}") == tag,
        "App version {actual} differs from {tag}"
    );
    for arch in ["arm64", "x86_64"] {
        cmd!(sh, "lipo {app}/Contents/MacOS/Pail -verify_arch {arch}")
            .quiet()
            .run()?;
    }
    Ok(())
}

fn update_cask(old: &str, version: &str, sha: &str) -> Result<String> {
    let field = |prefix: &str| -> Result<&str> {
        let mut fields = old
            .lines()
            .filter_map(|l| l.strip_prefix(prefix)?.strip_suffix('"'));
        let value = fields.next().context("Missing Homebrew cask field")?;
        ensure!(fields.next().is_none(), "Duplicate Homebrew cask field");
        Ok(value)
    };
    let current = field("  version \"")?;
    let hash = field("  sha256 \"")?;
    ensure!(
        stable(current)? <= stable(version)?,
        "The cask already has a newer version"
    );
    ensure!(
        current != version || hash == sha,
        "This version already has a different checksum"
    );
    Ok(old
        .replacen(
            &format!("  version \"{current}\""),
            &format!("  version \"{version}\""),
            1,
        )
        .replacen(
            &format!("  sha256 \"{hash}\""),
            &format!("  sha256 \"{sha}\""),
            1,
        ))
}

pub fn update_tap(sh: &Shell, tap: &Path, release: &Release) -> Result<()> {
    let _dir = sh.push_dir(tap);
    let path = tap.join(CASK);
    let old = fs::read_to_string(&path)?;
    let version = &release.tag[1..];
    let sha = release.sha.as_deref().context("No verified archive")?;
    let updated = update_cask(&old, version, sha)?;
    if updated != old {
        fs::write(path, updated)?;
        let message = format!("pail {version}");
        cmd!(sh, "git commit -m {message} -- {CASK}").run()?;
        cmd!(sh, "git push origin HEAD:refs/heads/main").run()?;
    }
    let head = cmd!(sh, "git rev-parse HEAD").read()?;
    let remote = cmd!(sh, "git ls-remote origin refs/heads/main").read()?;
    ensure!(
        remote == format!("{head}\trefs/heads/main"),
        "Could not verify the Homebrew push"
    );
    println!("Homebrew verified · {head:.10}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cask_edits_are_idempotent_and_never_downgrade_or_replace_a_digest() {
        let old = "cask \"pail\" do\n  version \"0.2.0\"\n  sha256 \"old\"\nend\n";
        assert!(update_cask(old, "0.1.9", "new").is_err());
        assert!(update_cask(old, "0.2.0", "new").is_err());
        let new = update_cask(old, "0.10.0", "new").unwrap();
        assert_eq!(new, old.replace("0.2.0", "0.10.0").replace("old", "new"));
        assert_eq!(update_cask(&new, "0.10.0", "new").unwrap(), new);
    }
}
