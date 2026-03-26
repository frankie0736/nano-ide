use std::path::Path;

use git2::{DiffOptions, Repository, StatusOptions};

use crate::model::repo_snapshot::{FileStatus, RepoSnapshot};

/// Load current git status into a RepoSnapshot.
pub fn load_snapshot(repo: &Repository) -> anyhow::Result<RepoSnapshot> {
    let branch = get_branch_name(repo);

    let mut staged = std::collections::HashMap::new();
    let mut unstaged = std::collections::HashMap::new();

    let mut opts = StatusOptions::new();
    opts.include_untracked(true).recurse_untracked_dirs(true);

    let statuses = repo.statuses(Some(&mut opts))?;

    for entry in statuses.iter() {
        let path = match entry.path() {
            Some(p) => p.to_string(),
            None => continue,
        };

        let status = entry.status();

        // Index (staged) changes
        if status.is_index_new() {
            staged.insert(path.clone(), FileStatus::Added);
        } else if status.is_index_modified() {
            staged.insert(path.clone(), FileStatus::Modified);
        } else if status.is_index_deleted() {
            staged.insert(path.clone(), FileStatus::Deleted);
        } else if status.is_index_renamed() {
            staged.insert(path.clone(), FileStatus::Renamed);
        }

        // Worktree (unstaged) changes
        if status.is_wt_new() {
            unstaged.insert(path.clone(), FileStatus::Untracked);
        } else if status.is_wt_modified() {
            unstaged.insert(path.clone(), FileStatus::Modified);
        } else if status.is_wt_deleted() {
            unstaged.insert(path.clone(), FileStatus::Deleted);
        } else if status.is_wt_renamed() {
            unstaged.insert(path.clone(), FileStatus::Renamed);
        }
    }

    Ok(RepoSnapshot {
        branch,
        staged,
        unstaged,
    })
}

/// Get the current branch name.
fn get_branch_name(repo: &Repository) -> String {
    match repo.head() {
        Ok(reference) => reference.shorthand().unwrap_or("HEAD").to_string(),
        Err(_) => "no branch".to_string(),
    }
}

/// Stage a file by repo-relative path.
pub fn stage_file(repo: &Repository, path: &str) -> anyhow::Result<()> {
    let mut index = repo.index()?;
    let abs = repo.workdir().unwrap().join(path);
    if abs.exists() {
        index.add_path(Path::new(path))?;
    } else {
        index.remove_path(Path::new(path))?;
    }
    index.write()?;
    Ok(())
}

/// Unstage a file by repo-relative path.
/// Handles unborn repos (no HEAD) by removing the entry from the index directly.
pub fn unstage_file(repo: &Repository, path: &str) -> anyhow::Result<()> {
    match repo.head() {
        Ok(head_ref) => {
            let tree = head_ref.peel_to_tree()?;
            repo.reset_default(Some(tree.as_object()), [path])?;
        }
        Err(_) => {
            // Unborn repo: no HEAD, so just remove from index
            let mut index = repo.index()?;
            index.remove_path(Path::new(path))?;
            index.write()?;
        }
    }
    Ok(())
}

/// Get diff for a specific file (unstaged changes).
/// For untracked files, shows full content as additions.
pub fn get_diff(repo: &Repository, path: &str) -> anyhow::Result<String> {
    let mut opts = DiffOptions::new();
    opts.pathspec(path);

    let diff = repo.diff_index_to_workdir(None, Some(&mut opts))?;

    let mut result = String::new();
    diff.print(git2::DiffFormat::Patch, |_delta, _hunk, line| {
        let prefix = match line.origin() {
            '+' => "+",
            '-' => "-",
            ' ' => " ",
            _ => "",
        };
        let content = std::str::from_utf8(line.content()).unwrap_or("");
        result.push_str(prefix);
        result.push_str(content);
        true
    })?;

    // Untracked files produce empty diff — show full content as additions
    if result.is_empty() {
        if let Some(workdir) = repo.workdir() {
            let abs = workdir.join(path);
            if let Ok(content) = std::fs::read_to_string(&abs) {
                result.push_str(&format!("=== new file: {}\n", path));
                for line in content.lines() {
                    result.push('+');
                    result.push_str(line);
                    result.push('\n');
                }
            }
        }
    }

    Ok(result)
}

/// Get diff for a staged file.
pub fn get_staged_diff(repo: &Repository, path: &str) -> anyhow::Result<String> {
    let mut opts = DiffOptions::new();
    opts.pathspec(path);

    let head_tree = match repo.head() {
        Ok(h) => Some(h.peel_to_tree()?),
        Err(_) => None,
    };

    let diff = repo.diff_tree_to_index(head_tree.as_ref(), None, Some(&mut opts))?;

    let mut result = String::new();
    diff.print(git2::DiffFormat::Patch, |_delta, _hunk, line| {
        let prefix = match line.origin() {
            '+' => "+",
            '-' => "-",
            ' ' => " ",
            _ => "",
        };
        let content = std::str::from_utf8(line.content()).unwrap_or("");
        result.push_str(prefix);
        result.push_str(content);
        true
    })?;

    Ok(result)
}

/// Commit staged changes.
pub fn commit(repo: &Repository, message: &str) -> anyhow::Result<()> {
    let sig = repo.signature()?;
    let mut index = repo.index()?;
    let tree_oid = index.write_tree()?;
    let tree = repo.find_tree(tree_oid)?;

    let parent = match repo.head() {
        Ok(h) => Some(h.peel_to_commit()?.into_object()),
        Err(_) => None,
    };

    let parents: Vec<&git2::Commit> = match &parent {
        Some(obj) => vec![obj.as_commit().unwrap()],
        None => vec![],
    };

    repo.commit(Some("HEAD"), &sig, &sig, message, &tree, &parents)?;
    Ok(())
}
