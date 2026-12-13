//! Wait for the release commit and publish only a verified, matching draft.
use crate::{PAIL, Release, package};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    path::Path,
    thread,
    time::{Duration, Instant},
};
use xshell::{Shell, cmd};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Run {
    database_id: u64,
    head_sha: String,
    status: String,
    conclusion: Option<String>,
    url: String,
}

fn passed(runs: &[Run], commit: &str) -> Result<bool> {
    let latest = runs
        .iter()
        .filter(|r| r.head_sha == commit)
        .max_by_key(|r| r.database_id);
    let Some(run) = latest.filter(|r| r.status == "completed") else {
        return Ok(false);
    };
    let result = run.conclusion.as_deref().unwrap_or("unknown");
    ensure!(
        result == "success",
        "CI ended with {result}. Check {}",
        run.url
    );
    println!("CI passed · {}", run.url);
    Ok(true)
}

pub fn wait_for_ci(sh: &Shell, commit: &str) -> Result<()> {
    println!("Waiting for CI on {commit:.10}…");
    let start = Instant::now();
    loop {
        let fields = "databaseId,headSha,status,conclusion,url";
        let json = cmd!(sh, "gh run list --workflow ci.yml --branch main --event push --commit {commit} --json {fields} --repo {PAIL}").read()?;
        if passed(&serde_json::from_str::<Vec<Run>>(&json)?, commit)? {
            return Ok(());
        }
        ensure!(
            start.elapsed() < Duration::from_secs(35 * 60),
            "Timed out waiting for release CI"
        );
        thread::sleep(Duration::from_secs(15));
    }
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    digest: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Published {
    is_draft: bool,
    is_prerelease: bool,
    assets: Vec<Asset>,
    body: String,
}

fn exists(sh: &Shell, tag: &str) -> Result<bool> {
    // A failed request must not be mistaken for a missing release.
    let tags = cmd!(
        sh,
        "gh release list --limit 100 --json tagName --jq .[].tagName --repo {PAIL}"
    )
    .read()?;
    Ok(tags.lines().any(|name| name == tag))
}

pub fn ensure_unpublished(sh: &Shell, tag: &str) -> Result<()> {
    ensure!(!exists(sh, tag)?, "GitHub already has a release for {tag}");
    Ok(())
}

fn view(sh: &Shell, tag: &str, sha: &str) -> Result<Published> {
    let json = cmd!(
        sh,
        "gh release view {tag} --json isDraft,isPrerelease,assets,body --repo {PAIL}"
    )
    .read()?;
    let release: Published = serde_json::from_str(&json)?;
    ensure!(
        !release.is_prerelease && release.body.contains(sha),
        "Release metadata differs from the saved release. Check GitHub."
    );
    Ok(release)
}

fn notes(sh: &Shell, tag: &str, filename: &str, sha: &str) -> Result<String> {
    let previous = cmd!(sh, "git describe --tags --abbrev=0 {tag}^").read()?;
    let format = "--format=- %s";
    let changes = cmd!(sh, "git log --reverse {format} {previous}..{tag}^").read()?;
    Ok(format!(
        "Install with Homebrew, which installs `sbx` too.

```sh
brew install --cask ryanmercadante/tap/pail
```

Or unzip `{filename}` and move `Pail.app` to Applications. It runs on macOS 11 or later,
on Apple silicon and Intel. The app is signed with Developer ID and notarized by Apple.

## Changes

{changes}

SHA-256 of the ZIP is `{sha}`.
"
    ))
}

pub fn publish(sh: &Shell, r: &mut Release, pending: &Path, temp: &Path) -> Result<()> {
    let tag = &r.tag;
    let version = &tag[1..];
    let filename = format!("Pail-{version}-macos-universal.zip");
    let archive = sh.current_dir().join("target/release").join(&filename);
    let existing = exists(sh, tag)?;
    if r.sha.is_none() {
        ensure!(
            !existing,
            "An unexpected release exists for {tag}. Check it before publishing."
        );
        println!("Building and notarizing. macOS may ask for Keychain approval for codesign.");
        cmd!(sh, "scripts/package.sh").run()?;
        package::verify(sh, &archive, tag)?;
        r.sha = Some(package::digest(sh, &archive)?);
        r.save(pending)?;
    }
    let sha = r.sha.as_deref().context("No verified archive")?;
    let check_archive = || -> Result<()> {
        ensure!(
            archive.is_file() && package::digest(sh, &archive)? == sha,
            "Missing or changed local archive"
        );
        Ok(())
    };
    if !existing {
        check_archive()?;
        r.check_remote(sh)?;
        let title = format!("Pail {version}");
        cmd!(sh, "gh release create {tag} --repo {PAIL} --verify-tag --draft --title {title} --notes-file -")
            .stdin(notes(sh, tag, &filename, sha)?).run()?;
    }
    let mut release = view(sh, tag, sha)?;
    let digest = format!("sha256:{sha}");
    let matches = |asset: &Asset| asset.name == filename && asset.digest.as_ref() == Some(&digest);
    if release.is_draft {
        if release.assets.is_empty() {
            check_archive()?;
            cmd!(sh, "gh release upload {tag} {archive} --repo {PAIL}").run()?;
            release = view(sh, tag, sha)?;
        }
        ensure!(
            release.is_draft && release.assets.len() == 1 && matches(&release.assets[0]),
            "Unexpected draft asset or checksum"
        );
        r.check_remote(sh)?;
        cmd!(sh, "gh release edit {tag} --draft=false --repo {PAIL}").run()?;
        release = view(sh, tag, sha)?;
    }
    ensure!(
        !release.is_draft && release.assets.iter().any(matches),
        "Check GitHub's published release and digest"
    );
    let url = format!("https://github.com/{PAIL}/releases/download/{tag}/{filename}");
    let download = temp.join(filename);
    cmd!(sh, "curl -fsSL --retry 3 --output {download} {url}").run()?;
    ensure!(
        package::digest(sh, &download)? == sha,
        "The public ZIP differs from the signed build. Tap unchanged."
    );
    package::verify(sh, &download, tag)?;
    println!("Verified {url}\nSHA-256 {sha}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ci_requires_the_latest_run_for_the_exact_commit() {
        let run = |id, sha: &str, result: Option<&str>| Run {
            database_id: id,
            head_sha: sha.into(),
            status: if result.is_some() {
                "completed"
            } else {
                "in_progress"
            }
            .into(),
            conclusion: result.map(str::to_owned),
            url: "CI".into(),
        };
        let mut runs = vec![run(9, "unrelated", Some("success"))];
        assert!(!passed(&runs, "release").unwrap());
        runs.push(run(1, "release", Some("success")));
        assert!(passed(&runs, "release").unwrap());
        runs.push(run(2, "release", None));
        assert!(!passed(&runs, "release").unwrap());
        runs.push(run(3, "release", Some("failure")));
        assert!(passed(&runs, "release").is_err());
    }
}
