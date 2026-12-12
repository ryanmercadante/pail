//! Git, as far as New Sandbox needs it: whether a folder is a repository, for clone mode.

use std::path::Path;

/// Whether `folder` is the top of a Git repository: it has a `.git` folder, or the `.git` file a
/// worktree or submodule has instead. A folder inside a repository isn't one.
pub fn is_repo(folder: &Path) -> bool {
    folder.join(".git").exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_has_a_git_folder_or_file() {
        let dir = std::env::temp_dir().join(format!("pail-git-{}", std::process::id()));
        let (repo, worktree, plain) = (dir.join("repo"), dir.join("worktree"), dir.join("plain"));
        for d in [&repo, &worktree, &plain] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::create_dir_all(repo.join(".git")).unwrap();
        std::fs::write(worktree.join(".git"), "gitdir: /elsewhere\n").unwrap();
        std::fs::create_dir_all(repo.join("src")).unwrap();

        assert!(is_repo(&repo));
        assert!(is_repo(&worktree));
        assert!(!is_repo(&plain));
        assert!(
            !is_repo(&repo.join("src")),
            "a folder inside isn't the repository"
        );
        assert!(!is_repo(&dir.join("missing")));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
