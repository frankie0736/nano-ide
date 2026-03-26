use std::path::PathBuf;

/// Workspace domain model: the root of all state.
/// PlainDir when no git repo is found, GitRepo when one is.
/// Git tab only exists in GitRepo variant — no defensive branches.
pub enum Workspace {
    PlainDir {
        root: PathBuf,
    },
    GitRepo {
        root: PathBuf,
        repo: git2::Repository,
    },
}

impl Workspace {
    /// Discover workspace from a directory path.
    /// Only git2::ErrorCode::NotFound maps to PlainDir;
    /// all other errors (permission denied, corrupt repo, etc.) propagate.
    pub fn discover(path: PathBuf) -> anyhow::Result<Self> {
        // Propagate I/O errors (permission denied, etc.) instead of collapsing to "not found"
        if !path.try_exists()? {
            anyhow::bail!("path does not exist: {}", path.display());
        }
        match git2::Repository::discover(&path) {
            Ok(repo) => {
                let root = repo
                    .workdir()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| path.clone());
                Ok(Workspace::GitRepo { root, repo })
            }
            Err(e) if e.code() == git2::ErrorCode::NotFound => {
                Ok(Workspace::PlainDir { root: path })
            }
            Err(e) => Err(e.into()),
        }
    }

    pub fn root(&self) -> &PathBuf {
        match self {
            Workspace::PlainDir { root } => root,
            Workspace::GitRepo { root, .. } => root,
        }
    }

    pub fn is_git(&self) -> bool {
        matches!(self, Workspace::GitRepo { .. })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn plain_dir_for_non_repo() {
        let tmp = std::env::temp_dir().join("nano_ide_test_plain");
        let _ = fs::create_dir_all(&tmp);
        let ws = Workspace::discover(tmp.clone()).unwrap();
        assert!(!ws.is_git());
        assert_eq!(*ws.root(), tmp);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn git_repo_detected() {
        let tmp = std::env::temp_dir().join("nano_ide_test_git");
        let _ = fs::remove_dir_all(&tmp);
        let _ = fs::create_dir_all(&tmp);
        git2::Repository::init(&tmp).unwrap();
        let ws = Workspace::discover(tmp.clone()).unwrap();
        assert!(ws.is_git());
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn nonexistent_path_errors() {
        let result = Workspace::discover(PathBuf::from("/nonexistent_path_abc123"));
        assert!(result.is_err());
    }
}
