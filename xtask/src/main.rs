//! Ship the remote main branch. Only temporary clones receive commits.
#![forbid(unsafe_code)]

mod github;
mod package;
mod source;

use anyhow::{Context, Result, bail, ensure};
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    io::{self, Write},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::ExitCode,
};
use xshell::{Shell, cmd};

const PAIL: &str = "ryanmercadante/pail";
const TAP: &str = "ryanmercadante/homebrew-tap";
const CASK: &str = "Casks/pail.rb";
const USAGE: &str = "Usage: scripts/ship.sh [--dry-run] patch|minor|major
       scripts/ship.sh --resume

Ship origin/main from a temporary clone.
  --dry-run   Preview and run local checks without publishing
  --resume    Finish the pending release";

#[derive(Clone, Copy, Debug, PartialEq)]
enum Level {
    Patch,
    Minor,
    Major,
}

impl Level {
    fn bump(self, v: Version) -> Result<Version> {
        let next = |n: u64| n.checked_add(1).context("Version number overflow");
        Ok(match self {
            Self::Patch => Version::new(v.major, v.minor, next(v.patch)?),
            Self::Minor => Version::new(v.major, next(v.minor)?, 0),
            Self::Major => Version::new(next(v.major)?, 0, 0),
        })
    }
}

#[derive(Debug, PartialEq)]
enum Action {
    New { level: Level, dry_run: bool },
    Resume,
    Tagged, // scripts/release.sh, after a manual cargo release
}

fn parse(args: &[&str]) -> Result<Action> {
    let (level, dry_run) = match args {
        ["--resume"] => return Ok(Action::Resume),
        ["--tagged"] => return Ok(Action::Tagged),
        ["--dry-run", level] | [level, "--dry-run"] => (level, true),
        [level] => (level, false),
        _ => bail!("{USAGE}"),
    };
    let level = match *level {
        "patch" => Level::Patch,
        "minor" => Level::Minor,
        "major" => Level::Major,
        _ => bail!("{USAGE}"),
    };
    Ok(Action::New { level, dry_run })
}

fn stable(version: &str) -> Result<Version> {
    let v = Version::parse(version)?;
    ensure!(
        v.pre.is_empty() && v.build.is_empty(),
        "Expected a stable Pail version"
    );
    Ok(v)
}

// Keep the original pending.json schema, including checkpoints made before signing.
#[derive(Serialize, Deserialize)]
struct Release {
    base: String,
    tag: String,
    commit: String,
    tag_object: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    sha: Option<String>,
}

impl Release {
    fn load(path: &Path) -> Result<Self> {
        let r: Self = serde_json::from_slice(&fs::read(path)?)?;
        stable(r.tag.strip_prefix('v').context("Invalid saved tag")?)?;
        let hex = |s: &str, length| s.len() == length && s.bytes().all(|c| c.is_ascii_hexdigit());
        ensure!(
            [&r.base, &r.commit, &r.tag_object]
                .iter()
                .all(|id| hex(id, 40))
                && r.sha.as_ref().is_none_or(|sha| hex(sha, 64)),
            "Invalid release checkpoint"
        );
        Ok(r)
    }

    fn save(&self, path: &Path) -> Result<()> {
        let mut temp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        serde_json::to_writer_pretty(&mut temp, self)?;
        temp.as_file().sync_all()?;
        temp.persist(path)?;
        Ok(())
    }

    fn check_remote(&self, sh: &Shell) -> Result<()> {
        source::check_remote(sh, &self.commit, &self.tag, Some(&self.tag_object))
    }
}

fn preflight(sh: &Shell, root: &Path, tap: &Path, building: bool) -> Result<()> {
    for (project, checkout) in [(PAIL, sh.current_dir().as_path()), (TAP, tap)] {
        let allowed = cmd!(sh, "gh api repos/{project} --jq .permissions.push").read()?;
        ensure!(
            allowed == "true",
            "Check gh login and push access to {project}"
        );
        for ident in ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"] {
            cmd!(sh, "git -C {checkout} var {ident}").read()?;
        }
    }
    ensure!(
        tap.join(CASK).is_file(),
        "Missing {CASK} on the tap's main branch"
    );
    ensure!(
        sh.current_dir().join(".github/workflows/ci.yml").is_file(),
        "Missing CI workflow"
    );
    if building {
        cmd!(sh, "cargo release --version").run()?;
        cmd!(sh, "cargo about --version").run()?;
        let targets = cmd!(sh, "rustup target list --installed").read()?;
        for arch in ["aarch64-apple-darwin", "x86_64-apple-darwin"] {
            ensure!(
                targets.lines().any(|t| t == arch),
                "Missing Rust target {arch}"
            );
        }
        let package = root.join("scripts/package.sh");
        cmd!(sh, "{package} --check").run()?;
    }
    println!("GitHub and Homebrew access checked.");
    Ok(())
}

fn confirm(tag: &str, source: &str) -> Result<bool> {
    print!("Ship {tag} from {:.10}? [y/N] ", source);
    io::stdout().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    Ok(matches!(
        answer.trim().to_ascii_lowercase().as_str(),
        "y" | "yes"
    ))
}

fn ship(action: Action, root: &Path, cache: &Path, pending: &Path) -> Result<()> {
    let _lock = fs::File::create(cache.join("lock"))?;
    _lock
        .try_lock()
        .context("Another release is running in this checkout")?;
    if action == Action::Resume {
        ensure!(
            pending.try_exists()?,
            "No interrupted release in this checkout"
        );
    } else {
        ensure!(
            !pending.try_exists()?,
            "A release is pending. Run scripts/ship.sh --resume"
        );
    }

    let sh = Shell::new()?;
    let temp = tempfile::Builder::new().prefix("pail-ship-").tempdir()?;
    let repo = temp.path().join("pail");
    let tap = temp.path().join("tap");
    source::clone_main(&sh, &source::remote(&sh, root, PAIL)?, &repo)?;
    sh.change_dir(&repo);
    // Cargo and package.sh (which uses relative paths) share a dedicated build cache.
    let build = cache.join("build");
    fs::create_dir_all(&build)?;
    symlink(&build, repo.join("target"))?;
    sh.set_var("CARGO_TARGET_DIR", &build);

    let source = cmd!(sh, "git rev-parse HEAD").read()?;
    let (tag, saved) = match action {
        Action::New { level, dry_run } => {
            let current = source::version(&sh)?;
            let tag = format!("v{}", level.bump(current.clone())?);
            if !source::preview(&sh, root, &source, &current, &tag)? {
                println!("No new commits on origin/main. Nothing to ship.");
                if !dry_run {
                    return Ok(());
                }
            }
            (tag, None)
        }
        Action::Resume => {
            let r = Release::load(pending)?;
            if source == r.base && r.sha.is_none() {
                // The atomic push never landed. Repeat only the approved bump.
                source::check_remote(&sh, &source, &r.tag, None)?;
                (r.tag, None)
            } else {
                ensure!(source == r.commit, "GitHub main moved since this release");
                (r.tag.clone(), Some(r))
            }
        }
        Action::Tagged => {
            let r = source::manual(&sh, root, &source)?;
            (r.tag.clone(), Some(r))
        }
    };
    if let Some(r) = &saved {
        source::check_commit(&sh, r)?;
        r.check_remote(&sh)?;
    }

    let tap_path = env::var_os("PAIL_TAP").map(PathBuf::from);
    let tap_url = match tap_path {
        Some(path) => source::remote(&sh, &path.canonicalize().context("Check PAIL_TAP")?, TAP)?,
        None if root.join("../homebrew-tap").exists() => {
            source::remote(&sh, &root.join("../homebrew-tap"), TAP)?
        }
        None => format!("https://github.com/{TAP}.git"),
    };
    source::clone_main(&sh, &tap_url, &tap)?;
    preflight(
        &sh,
        root,
        &tap,
        saved.as_ref().and_then(|r| r.sha.as_ref()).is_none(),
    )?;

    let mut release = if let Some(r) = saved {
        if action == Action::Tagged {
            github::ensure_unpublished(&sh, &tag)?;
            r.save(pending)?;
        }
        r
    } else {
        let dry = matches!(action, Action::New { dry_run: true, .. });
        if !dry && action != Action::Resume && !confirm(&tag, &source)? {
            println!("Cancelled.");
            return Ok(());
        }
        let Some(r) = source::prepare(&sh, source, tag, dry, pending)? else {
            println!("Dry run complete. Nothing pushed, signed or published.");
            return Ok(());
        };
        r
    };

    println!("Release {} · {}", release.tag, release.commit);
    release.check_remote(&sh)?;
    github::wait_for_ci(&sh, &release.commit)?;
    release.check_remote(&sh)?;
    github::publish(&sh, &mut release, pending, temp.path())?;
    release.check_remote(&sh)?;
    package::update_tap(&sh, &tap, &release)?;
    fs::remove_file(pending)?;
    println!(
        "Released Pail {} · https://github.com/{PAIL}/releases/tag/{}",
        release.tag, release.tag
    );
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    if matches!(args.as_slice(), ["--help" | "-h"]) {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    let Ok(action) = parse(&args) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let root = env::current_dir().expect("Pail checkout");
    let cache = root.join("target/ship");
    let pending = cache.join("pending.json");
    let result = fs::create_dir_all(&cache)
        .map_err(anyhow::Error::from)
        .and_then(|_| ship(action, &root, &cache, &pending));
    if let Err(error) = result {
        eprintln!("Stopped. {error:#}");
        if pending.exists() {
            eprintln!("After resolving the issue, run scripts/ship.sh --resume.");
        }
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_modes_and_versions() {
        for (name, expected) in [("patch", "1.2.4"), ("minor", "1.3.0"), ("major", "2.0.0")] {
            let Action::New {
                level,
                dry_run: true,
            } = parse(&["--dry-run", name]).unwrap()
            else {
                panic!()
            };
            assert_eq!(
                level.bump(stable("1.2.3").unwrap()).unwrap().to_string(),
                expected
            );
            assert_eq!(
                parse(&[name]).unwrap(),
                Action::New {
                    level,
                    dry_run: false
                }
            );
        }
        for args in [
            &[][..],
            &["--resume", "minor"],
            &["--dry-run"],
            &["--dry-run", "--tagged"],
            &["1.0.0"],
        ] {
            assert!(parse(args).is_err());
        }
    }
}
