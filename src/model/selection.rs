use std::path::{Component, Path, PathBuf};

/// Workspace-scoped relative path. Used as the unified identity for files
/// across explorer, git panel, preview, and editor.
/// Always relative to workspace root — resolved to absolute only at I/O boundaries.
/// Invariant: normalized, no absolute prefix, no `.` or `..` components.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct WsPath(String);

impl WsPath {
    /// Create a WsPath from a relative path string.
    /// Normalizes and rejects absolute paths and parent traversals.
    pub fn new(rel: impl AsRef<str>) -> anyhow::Result<Self> {
        let input = rel.as_ref();
        let path = Path::new(input);

        // Reject absolute paths
        if path.is_absolute() {
            anyhow::bail!("WsPath must be relative, got: {}", input);
        }

        // Normalize: collect only Normal components, reject ParentDir
        let mut parts: Vec<&str> = Vec::new();
        for comp in path.components() {
            match comp {
                Component::Normal(s) => {
                    parts.push(s.to_str().unwrap_or(""));
                }
                Component::ParentDir => {
                    anyhow::bail!("WsPath cannot contain '..': {}", input);
                }
                Component::CurDir => {
                    // skip `.`
                }
                Component::Prefix(_) | Component::RootDir => {
                    anyhow::bail!("WsPath must be relative, got: {}", input);
                }
            }
        }

        if parts.is_empty() {
            anyhow::bail!("WsPath cannot be empty");
        }

        Ok(Self(parts.join("/")))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Resolve to absolute path given workspace root.
    pub fn to_absolute(&self, root: &Path) -> PathBuf {
        root.join(&self.0)
    }
}

impl std::fmt::Display for WsPath {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The single source of truth for "what is currently selected".
/// Preview content is derived from this — never stored independently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    None,
    File(WsPath),
}

impl Selection {
    pub fn ws_path(&self) -> Option<&WsPath> {
        match self {
            Selection::None => None,
            Selection::File(p) => Some(p),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_file_from_different_sources_compares_equal() {
        let from_explorer = WsPath::new("internal/cmdexec/exec.go").unwrap();
        let from_git = WsPath::new("internal/cmdexec/exec.go").unwrap();
        assert_eq!(from_explorer, from_git);
    }

    #[test]
    fn resolve_to_absolute() {
        let ws = WsPath::new("src/main.rs").unwrap();
        let abs = ws.to_absolute(Path::new("/home/user/project"));
        assert_eq!(abs, PathBuf::from("/home/user/project/src/main.rs"));
    }

    #[test]
    fn rejects_absolute_path() {
        assert!(WsPath::new("/etc/passwd").is_err());
    }

    #[test]
    fn rejects_parent_traversal() {
        assert!(WsPath::new("../escape").is_err());
        assert!(WsPath::new("a/../../etc").is_err());
    }

    #[test]
    fn normalizes_current_dir() {
        let ws = WsPath::new("./src/main.rs").unwrap();
        assert_eq!(ws.as_str(), "src/main.rs");
    }

    #[test]
    fn equivalent_spellings_are_equal() {
        let a = WsPath::new("src/./main.rs").unwrap();
        let b = WsPath::new("src/main.rs").unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn rejects_empty() {
        assert!(WsPath::new("").is_err());
    }
}
