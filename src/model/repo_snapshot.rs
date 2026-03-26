use std::collections::HashMap;

/// Git file status, used across explorer badges and git panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileStatus {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
}

impl FileStatus {
    pub fn label(&self) -> &'static str {
        match self {
            FileStatus::Added => "A",
            FileStatus::Modified => "M",
            FileStatus::Deleted => "D",
            FileStatus::Renamed => "R",
            FileStatus::Untracked => "U",
        }
    }
}

/// Single source of truth for all git state. Explorer badges, git panel lists,
/// and statusbar all project from this.
pub struct RepoSnapshot {
    pub branch: String,
    pub staged: HashMap<String, FileStatus>, // repo-relative path → status
    pub unstaged: HashMap<String, FileStatus>, // repo-relative path → status
}

impl RepoSnapshot {
    #[cfg(test)]
    pub fn empty() -> Self {
        Self {
            branch: String::new(),
            staged: HashMap::new(),
            unstaged: HashMap::new(),
        }
    }

    /// Get the combined status for a path (for explorer badge).
    /// Staged takes precedence for display.
    pub fn status_for(&self, ws_path: &str) -> Option<FileStatus> {
        self.staged
            .get(ws_path)
            .or_else(|| self.unstaged.get(ws_path))
            .copied()
    }

    /// Check if a directory path has any changed files underneath it.
    pub fn dir_has_changes(&self, dir_path: &str) -> bool {
        let prefix = if dir_path.is_empty() {
            String::new()
        } else {
            format!("{}/", dir_path)
        };
        self.staged.keys().any(|k| k.starts_with(&prefix))
            || self.unstaged.keys().any(|k| k.starts_with(&prefix))
    }

    /// Get sorted list of staged entries.
    pub fn staged_entries(&self) -> Vec<(String, FileStatus)> {
        let mut entries: Vec<_> = self.staged.iter().map(|(k, v)| (k.clone(), *v)).collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries
    }

    /// Get sorted list of unstaged entries.
    pub fn unstaged_entries(&self) -> Vec<(String, FileStatus)> {
        let mut entries: Vec<_> = self.unstaged.iter().map(|(k, v)| (k.clone(), *v)).collect();
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        entries
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_for_prefers_staged() {
        let mut snap = RepoSnapshot::empty();
        snap.staged.insert("a.rs".into(), FileStatus::Added);
        snap.unstaged.insert("a.rs".into(), FileStatus::Modified);
        assert_eq!(snap.status_for("a.rs"), Some(FileStatus::Added));
    }

    #[test]
    fn dir_has_changes_detects_nested() {
        let mut snap = RepoSnapshot::empty();
        snap.unstaged
            .insert("src/foo/bar.rs".into(), FileStatus::Modified);
        assert!(snap.dir_has_changes("src"));
        assert!(snap.dir_has_changes("src/foo"));
        assert!(!snap.dir_has_changes("lib"));
    }

    #[test]
    fn sorted_entries() {
        let mut snap = RepoSnapshot::empty();
        snap.staged.insert("z.rs".into(), FileStatus::Added);
        snap.staged.insert("a.rs".into(), FileStatus::Modified);
        let entries = snap.staged_entries();
        assert_eq!(entries[0].0, "a.rs");
        assert_eq!(entries[1].0, "z.rs");
    }
}
