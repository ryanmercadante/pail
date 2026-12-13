//! Select the release source, verify the version-only diff and push both refs together.
use crate::{Release, github, stable};
use anyhow::{Context, Result, ensure};
use semver::Version;
use std::{ops::Range, path::Path};
use toml_edit::Document;
use xshell::{Shell, cmd};

pub fn remote(sh: &Shell, repo: &Path, expected: &str) -> Result<String> {
    let url = cmd!(sh, "git -C {repo} remote get-url origin").read()?;
    let path = url.strip_suffix(".git").unwrap_or(&url);
    ensure!(
        [
            "https://github.com/",
            "git@github.com:",
            "ssh://git@github.com/"
        ]
        .iter()
        .any(|prefix| path.strip_prefix(prefix) == Some(expected)),
        "Expected the origin for github.com/{expected} in {}",
        repo.display()
    );
    Ok(url)
}

pub fn clone_main(sh: &Shell, url: &str, dest: &Path) -> Result<()> {
    cmd!(sh, "git clone --quiet --branch main -- {url} {dest}")
        .quiet()
        .run()?;
    Ok(())
}

// Keep the exact location so a dependency with the same version can't be bumped by mistake.
fn manifest_version(manifest: &str) -> Result<(Version, Range<usize>)> {
    let doc = Document::parse(manifest).context("Invalid Cargo.toml")?;
    let package = match doc.get("workspace") {
        Some(workspace) => workspace.get("package"),
        // A pending release may predate the workspace.
        None => doc
            .get("package")
            .filter(|p| p.get("name").and_then(|n| n.as_str()) == Some("pail")),
    };
    let item = package
        .and_then(|p| p.get("version"))
        .context("Missing Pail version in Cargo.toml")?;
    let version = stable(
        item.as_str()
            .context("Expected a string for Pail's version")?,
    )?;
    Ok((version, item.span().context("Missing version location")?))
}

pub fn version(sh: &Shell) -> Result<Version> {
    Ok(manifest_version(&sh.read_file("Cargo.toml")?)?.0)
}

pub fn preview(sh: &Shell, root: &Path, base: &str, current: &Version, tag: &str) -> Result<bool> {
    let previous = cmd!(sh, "git describe --tags --abbrev=0 --match v[0-9]*").read()?;
    ensure!(
        previous == format!("v{current}"),
        "Cargo.toml says {current} but the last tag was {previous}"
    );
    let included = cmd!(sh, "git log --reverse --oneline {previous}..{base}").read()?;
    cmd!(sh, "git fetch --quiet --no-tags {root} HEAD")
        .quiet()
        .run()?;
    let excluded = cmd!(sh, "git log --oneline {base}..FETCH_HEAD").read()?;
    println!("Pail {previous} → {tag}   ·   origin/main {base:.10}   ·   Apple silicon + Intel");
    for (title, log) in [
        ("Included", &included),
        ("Excluded local commits", &excluded),
    ] {
        println!("{title} ({})", log.lines().count());
        for line in log.lines() {
            println!("  {line}");
        }
    }
    if !cmd!(sh, "git -C {root} status --porcelain")
        .read()?
        .is_empty()
    {
        println!("  Uncommitted changes also stay local.");
    }
    Ok(!included.is_empty())
}

pub fn check_remote(sh: &Shell, commit: &str, tag: &str, object: Option<&str>) -> Result<()> {
    let tag_ref = format!("refs/tags/{tag}");
    let refs = cmd!(sh, "git ls-remote origin refs/heads/main {tag_ref}").read()?;
    let find = |name: &str| {
        refs.lines().find_map(|line| {
            let (id, reference) = line.split_once('\t')?;
            (reference == name).then_some(id)
        })
    };
    ensure!(
        find("refs/heads/main") == Some(commit),
        "GitHub main changed. Check the release source."
    );
    ensure!(find(&tag_ref) == object, "Unexpected remote tag for {tag}");
    Ok(())
}

fn tagged(sh: &Shell, base: String, tag: String) -> Result<Release> {
    Ok(Release {
        commit: cmd!(sh, "git rev-parse HEAD").read()?,
        tag_object: cmd!(sh, "git rev-parse refs/tags/{tag}").read()?,
        base,
        tag,
        sha: None,
    })
}

pub fn manual(sh: &Shell, root: &Path, source: &str) -> Result<Release> {
    ensure!(
        cmd!(sh, "git -C {root} branch --show-current").read()? == "main"
            && cmd!(sh, "git -C {root} rev-parse HEAD").read()? == source
            && cmd!(sh, "git -C {root} status --porcelain --untracked-files=no")
                .read()?
                .is_empty(),
        "Run scripts/release.sh from the clean tagged main checkout"
    );
    tagged(
        sh,
        cmd!(sh, "git rev-parse HEAD^").read()?,
        format!("v{}", version(sh)?),
    )
}

pub fn check_commit(sh: &Shell, release: &Release) -> Result<()> {
    let Release {
        base, tag, commit, ..
    } = release;
    ensure!(
        cmd!(sh, "git rev-parse HEAD^").read()? == *base,
        "Unexpected release parent"
    );
    let tag_commit = format!("refs/tags/{tag}^{{commit}}");
    ensure!(
        cmd!(sh, "git rev-parse {tag_commit}").read()? == *commit
            && cmd!(sh, "git rev-parse HEAD").read()? == *commit,
        "The release tag and HEAD differ"
    );
    let new = version(sh)?;
    ensure!(
        format!("v{new}") == *tag,
        "The tag and package version differ"
    );
    ensure!(
        cmd!(sh, "git status --porcelain").read()?.is_empty(),
        "The release checkout has changes"
    );
    cmd!(
        sh,
        "git diff --exit-code {base} HEAD -- . :!Cargo.toml :!Cargo.lock"
    )
    .quiet()
    .run()?;
    let mut manifest = cmd!(sh, "git show {base}:Cargo.toml").read()?;
    let (old, span) = manifest_version(&manifest)?;
    manifest.replace_range(span, &format!("\"{new}\""));
    ensure!(
        old != new && cmd!(sh, "git show HEAD:Cargo.toml").read()? == manifest,
        "Expected only Pail's version to change in Cargo.toml"
    );
    let lock = cmd!(sh, "git show {base}:Cargo.lock").read()?;
    let entry = |v: &Version| format!("name = \"pail\"\nversion = \"{v}\"");
    let expected = lock.replacen(&entry(&old), &entry(&new), 1);
    ensure!(
        expected != lock && cmd!(sh, "git show HEAD:Cargo.lock").read()? == expected,
        "Expected only Pail's version to change in Cargo.lock"
    );
    Ok(())
}

pub fn prepare(
    sh: &Shell,
    base: String,
    tag: String,
    dry: bool,
    pending: &Path,
) -> Result<Option<Release>> {
    check_remote(sh, &base, &tag, None)?;
    github::ensure_unpublished(sh, &tag)?;
    cmd!(sh, "cargo fmt --all --check").run()?;
    cmd!(
        sh,
        "cargo clippy --workspace --locked --all-targets -- -D warnings"
    )
    .run()?;
    // The hook in release.toml runs the tests on both paths.
    let version = &tag[1..];
    let cargo = cmd!(sh, "cargo release -p pail {version} --no-push --no-confirm");
    if dry {
        cargo.run()?;
        return Ok(None);
    }
    cargo.arg("--execute").run()?;
    let release = tagged(sh, base, tag)?;
    check_commit(sh, &release)?;
    let tag = &release.tag;
    check_remote(sh, &release.base, tag, None)?;
    // A dropped connection can hide a successful push. Save both IDs first.
    release.save(pending)?;
    cmd!(
        sh,
        "git push --atomic origin HEAD:refs/heads/main refs/tags/{tag}"
    )
    .run()?;
    Ok(Some(release))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_the_workspace_version() -> Result<()> {
        let manifest = r#"[workspace.dependencies.example]
version = "9.0.0"
[workspace.package]
version = "1.2.3" # release
"#;
        let (version, span) = manifest_version(manifest)?;
        assert_eq!(version, Version::new(1, 2, 3));
        assert_eq!(&manifest[span], "\"1.2.3\"");
        assert!(manifest_version("[workspace.dependencies.example]\nversion = '9.0.0'").is_err());
        Ok(())
    }

    #[test]
    fn accepts_pre_workspace_pail_releases() -> Result<()> {
        let (version, _) = manifest_version("[package]\nname = 'pail'\nversion = '0.3.0'")?;
        assert_eq!(version, Version::new(0, 3, 0));
        Ok(())
    }
}
