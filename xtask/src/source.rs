//! Select the release source, verify the version-only diff and push both refs together.
use crate::{Release, github, stable};
use anyhow::{Context, Result, ensure};
use semver::Version;
use std::path::Path;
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

fn manifest_version(manifest: &str) -> Result<Version> {
    let value = manifest
        .lines()
        .find_map(|line| line.strip_prefix("version = \"")?.strip_suffix('"'))
        .context("Missing Pail version in Cargo.toml")?;
    stable(value)
}

pub fn version(sh: &Shell) -> Result<Version> {
    manifest_version(&sh.read_file("Cargo.toml")?)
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
    let old = manifest_version(&cmd!(sh, "git show {base}:Cargo.toml").read()?)?;
    for (file, prefix) in [("Cargo.toml", ""), ("Cargo.lock", "name = \"pail\"\n")] {
        let before = cmd!(sh, "git show {base}:{file}").read()?;
        let line = |v: &Version| format!("{prefix}version = \"{v}\"");
        let expected = before.replacen(&line(&old), &line(&new), 1);
        ensure!(
            expected != before && cmd!(sh, "git show HEAD:{file}").read()? == expected,
            "Expected only Pail's version to change in {file}"
        );
    }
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
    cmd!(sh, "cargo fmt --check").run()?;
    cmd!(sh, "cargo clippy --locked --all-targets -- -D warnings").run()?;
    // The hook in release.toml runs the tests on both paths.
    let version = &tag[1..];
    let cargo = cmd!(sh, "cargo release {version} --no-push --no-confirm");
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
