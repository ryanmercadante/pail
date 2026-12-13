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
    verify_bundle(sh, &app, tag)?;
    cmd!(sh, "xcrun stapler validate -q {app}").quiet().run()?;
    cmd!(sh, "spctl --assess --type execute {app}")
        .quiet()
        .run()?;
    Ok(())
}

// The ad hoc CI build, signed archive and public download carry the same resources.
fn verify_bundle(sh: &Shell, app: &Path, tag: &str) -> Result<()> {
    cmd!(sh, "codesign --verify --strict {app}").quiet().run()?;
    for key in ["CFBundleShortVersionString", "CFBundleVersion"] {
        let actual = cmd!(
            sh,
            "plutil -extract {key} raw -o - {app}/Contents/Info.plist"
        )
        .read()?;
        ensure!(
            format!("v{actual}") == tag,
            "{key} {actual} differs from {tag}"
        );
    }
    for arch in ["arm64", "x86_64"] {
        cmd!(sh, "lipo {app}/Contents/MacOS/Pail -verify_arch {arch}")
            .quiet()
            .run()?;
    }
    let notices = app.join("Contents/Resources/THIRD_PARTY_NOTICES.txt");
    check_notices(&fs::read_to_string(notices).context("Cannot read third-party notices")?)
}

fn check_notices(text: &str) -> Result<()> {
    // Check cargo-about's dependency list and the licenses appended by package.sh.
    for marker in [
        "\n  rune ",
        "\n  rune-kit ",
        "\n  serde ",
        "Rune (https://github.com/anomalyco/rune)\n\nMIT License",
        "# Third-Party Notices",
        "The Inter Project Authors",
    ] {
        ensure!(
            text.contains(marker),
            "Third-party notices missing {marker:?}"
        );
    }
    for name in ["pail", "pail-core", "pail-xtask"] {
        let prefix = format!("  {name} ");
        ensure!(
            !text.lines().any(|line| line.starts_with(&prefix)),
            "Third-party notices include {name}"
        );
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
    #[ignore = "requires scripts/package.sh --local"]
    fn local_universal_app() -> Result<()> {
        let sh = Shell::new()?;
        sh.change_dir(Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap());
        let tag = format!("v{}", crate::source::version(&sh)?);
        let app = sh.current_dir().join("target/release/Pail.app");
        verify_bundle(&sh, &app, &tag)?;
        ensure!(
            fs::read(app.join("Contents/Resources/LICENSE.txt"))?
                == sh.read_binary_file("LICENSE")?,
            "Pail license differs from LICENSE"
        );
        Ok(())
    }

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
