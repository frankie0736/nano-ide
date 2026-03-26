use std::path::PathBuf;

use crate::model::selection::WsPath;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NodeKind {
    Dir,
    File,
}

pub struct FileNode {
    pub name: String,
    #[allow(dead_code)]
    pub path: PathBuf, // absolute path
    pub ws_path: String, // workspace-relative, for WsPath construction
    pub kind: NodeKind,
    pub children: Vec<FileNode>,
    pub expanded: bool,
}

/// A flattened visible entry, rebuilt after any expand/collapse.
#[derive(Clone, Debug)]
pub struct FlatEntry {
    pub depth: usize,
    pub name: String,
    pub ws_path: String,
    pub kind: NodeKind,
    pub expanded: bool,
    /// Index path into the tree for mutation (e.g. [0, 2, 1] = root.children[0].children[2].children[1])
    pub tree_path: Vec<usize>,
}

pub struct FileTree {
    pub root: FileNode,
    pub flat: Vec<FlatEntry>,
    pub selected: usize,
    pub scroll_offset: usize,
}

impl FileTree {
    pub fn new(root: FileNode) -> Self {
        let mut tree = Self {
            root,
            flat: Vec::new(),
            selected: 0,
            scroll_offset: 0,
        };
        tree.rebuild_flat();
        tree
    }

    /// Rebuild the flat list from the tree. Called after any expand/collapse.
    pub fn rebuild_flat(&mut self) {
        self.flat.clear();
        Self::flatten_node(&self.root, 0, &mut Vec::new(), &mut self.flat);
        // Clamp selection
        if !self.flat.is_empty() && self.selected >= self.flat.len() {
            self.selected = self.flat.len() - 1;
        }
    }

    fn flatten_node(
        node: &FileNode,
        depth: usize,
        tree_path: &mut Vec<usize>,
        out: &mut Vec<FlatEntry>,
    ) {
        // Skip the root node itself (depth 0 is the workspace root)
        if depth > 0 {
            out.push(FlatEntry {
                depth: depth - 1,
                name: node.name.clone(),
                ws_path: node.ws_path.clone(),
                kind: node.kind.clone(),
                expanded: node.expanded,
                tree_path: tree_path.clone(),
            });
        }

        if node.kind == NodeKind::Dir && (node.expanded || depth == 0) {
            for (i, child) in node.children.iter().enumerate() {
                tree_path.push(i);
                Self::flatten_node(child, depth + 1, tree_path, out);
                tree_path.pop();
            }
        }
    }

    /// Get mutable reference to a node by tree_path.
    fn node_at_mut<'a>(root: &'a mut FileNode, tree_path: &[usize]) -> &'a mut FileNode {
        let mut current = root;
        for &idx in tree_path {
            current = &mut current.children[idx];
        }
        current
    }

    /// Toggle expand/collapse of the selected entry.
    pub fn toggle_selected(&mut self) {
        if let Some(entry) = self.flat.get(self.selected) {
            if entry.kind == NodeKind::Dir {
                let path = entry.tree_path.clone();
                let node = Self::node_at_mut(&mut self.root, &path);
                node.expanded = !node.expanded;
                self.rebuild_flat();
            }
        }
    }

    /// Collapse the selected directory, or move to parent if already collapsed/is file.
    pub fn collapse_or_parent(&mut self) {
        if let Some(entry) = self.flat.get(self.selected) {
            if entry.kind == NodeKind::Dir && entry.expanded {
                // Collapse this directory
                let path = entry.tree_path.clone();
                let node = Self::node_at_mut(&mut self.root, &path);
                node.expanded = false;
                self.rebuild_flat();
            } else if !entry.tree_path.is_empty() {
                // Move to parent
                let parent_path: Vec<usize> = entry.tree_path[..entry.tree_path.len() - 1].to_vec();
                if let Some(idx) = self.flat.iter().position(|e| e.tree_path == parent_path) {
                    self.selected = idx;
                }
            }
        }
    }

    /// Expand the selected directory, or do nothing if file.
    pub fn expand_or_enter(&mut self) {
        if let Some(entry) = self.flat.get(self.selected) {
            if entry.kind == NodeKind::Dir && !entry.expanded {
                let path = entry.tree_path.clone();
                let node = Self::node_at_mut(&mut self.root, &path);
                node.expanded = true;
                self.rebuild_flat();
            }
        }
    }

    pub fn move_up(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
        }
    }

    pub fn move_down(&mut self) {
        if self.selected + 1 < self.flat.len() {
            self.selected += 1;
        }
    }

    /// Get the WsPath of the currently selected entry, if it's a file.
    pub fn selected_ws_path(&self) -> Option<WsPath> {
        self.flat.get(self.selected).and_then(|entry| {
            if entry.kind == NodeKind::File {
                WsPath::new(&entry.ws_path).ok()
            } else {
                None
            }
        })
    }

    /// Get the raw ws_path string of the currently selected entry (file or dir).
    pub fn selected_ws_path_raw(&self) -> Option<&str> {
        self.flat.get(self.selected).map(|e| e.ws_path.as_str())
    }

    /// Ensure selected item is visible within the viewport.
    pub fn ensure_visible(&mut self, viewport_height: usize) {
        if viewport_height == 0 {
            return;
        }
        if self.selected < self.scroll_offset {
            self.scroll_offset = self.selected;
        } else if self.selected >= self.scroll_offset + viewport_height {
            self.scroll_offset = self.selected - viewport_height + 1;
        }
    }

    /// Scroll viewport up by N lines without changing selection.
    pub fn scroll_viewport_up(&mut self, lines: usize) {
        self.scroll_offset = self.scroll_offset.saturating_sub(lines);
    }

    /// Scroll viewport down by N lines without changing selection.
    /// Clamps to last full page to avoid blank space.
    pub fn scroll_viewport_down(&mut self, lines: usize, viewport_height: usize) {
        let max = self.flat.len().saturating_sub(viewport_height);
        self.scroll_offset = (self.scroll_offset + lines).min(max);
    }

    /// Collect ws_paths of all currently expanded directories.
    pub fn expanded_paths(&self) -> std::collections::HashSet<String> {
        let mut set = std::collections::HashSet::new();
        Self::collect_expanded(&self.root, &mut set);
        set
    }

    fn collect_expanded(node: &FileNode, set: &mut std::collections::HashSet<String>) {
        if node.kind == NodeKind::Dir && node.expanded && !node.ws_path.is_empty() {
            set.insert(node.ws_path.clone());
        }
        for child in &node.children {
            Self::collect_expanded(child, set);
        }
    }

    /// Restore expanded state from a set of ws_paths.
    pub fn restore_expanded(&mut self, paths: &std::collections::HashSet<String>) {
        Self::apply_expanded(&mut self.root, paths);
        self.rebuild_flat();
    }

    fn apply_expanded(node: &mut FileNode, paths: &std::collections::HashSet<String>) {
        if node.kind == NodeKind::Dir && !node.ws_path.is_empty() {
            node.expanded = paths.contains(&node.ws_path);
        }
        for child in &mut node.children {
            Self::apply_expanded(child, paths);
        }
    }

    /// Clamp scroll_offset to a valid range for the given viewport height.
    /// Call after viewport height changes (e.g. terminal resize).
    pub fn clamp_viewport(&mut self, viewport_height: usize) {
        let max = self.flat.len().saturating_sub(viewport_height);
        if self.scroll_offset > max {
            self.scroll_offset = max;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_tree() -> FileTree {
        // root/
        //   cmd/
        //     main.go
        //   internal/
        //     exec.go
        //     parse.go
        //   go.mod
        let root = FileNode {
            name: "root".into(),
            path: "/test/root".into(),
            ws_path: "".into(),
            kind: NodeKind::Dir,
            expanded: true,
            children: vec![
                FileNode {
                    name: "cmd".into(),
                    path: "/test/root/cmd".into(),
                    ws_path: "cmd".into(),
                    kind: NodeKind::Dir,
                    expanded: false,
                    children: vec![FileNode {
                        name: "main.go".into(),
                        path: "/test/root/cmd/main.go".into(),
                        ws_path: "cmd/main.go".into(),
                        kind: NodeKind::File,
                        expanded: false,
                        children: vec![],
                    }],
                },
                FileNode {
                    name: "internal".into(),
                    path: "/test/root/internal".into(),
                    ws_path: "internal".into(),
                    kind: NodeKind::Dir,
                    expanded: true,
                    children: vec![
                        FileNode {
                            name: "exec.go".into(),
                            path: "/test/root/internal/exec.go".into(),
                            ws_path: "internal/exec.go".into(),
                            kind: NodeKind::File,
                            expanded: false,
                            children: vec![],
                        },
                        FileNode {
                            name: "parse.go".into(),
                            path: "/test/root/internal/parse.go".into(),
                            ws_path: "internal/parse.go".into(),
                            kind: NodeKind::File,
                            expanded: false,
                            children: vec![],
                        },
                    ],
                },
                FileNode {
                    name: "go.mod".into(),
                    path: "/test/root/go.mod".into(),
                    ws_path: "go.mod".into(),
                    kind: NodeKind::File,
                    expanded: false,
                    children: vec![],
                },
            ],
        };
        FileTree::new(root)
    }

    #[test]
    fn flatten_shows_expanded_dirs() {
        let tree = make_tree();
        let names: Vec<&str> = tree.flat.iter().map(|e| e.name.as_str()).collect();
        // cmd (collapsed), internal (expanded with 2 children), go.mod
        assert_eq!(
            names,
            vec!["cmd", "internal", "exec.go", "parse.go", "go.mod"]
        );
    }

    #[test]
    fn expand_collapse_updates_flat() {
        let mut tree = make_tree();
        // Select "cmd" (index 0) and expand
        tree.selected = 0;
        tree.expand_or_enter();
        let names: Vec<&str> = tree.flat.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["cmd", "main.go", "internal", "exec.go", "parse.go", "go.mod"]
        );

        // Collapse "cmd" again
        tree.selected = 0;
        tree.toggle_selected();
        let names: Vec<&str> = tree.flat.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(
            names,
            vec!["cmd", "internal", "exec.go", "parse.go", "go.mod"]
        );
    }

    #[test]
    fn selection_clamps_after_collapse() {
        let mut tree = make_tree();
        // Expand cmd first
        tree.selected = 0;
        tree.expand_or_enter();
        // Select "main.go" (index 1 after expand)
        tree.selected = 1;
        // Collapse "cmd" (go back to index 0)
        tree.selected = 0;
        tree.toggle_selected();
        // Selection should still be valid
        assert!(tree.selected < tree.flat.len());
    }

    #[test]
    fn collapse_or_parent_moves_to_parent() {
        let mut tree = make_tree();
        // Select "exec.go" (index 2, inside expanded "internal")
        tree.selected = 2;
        tree.collapse_or_parent();
        // Should move to "internal" (index 1)
        assert_eq!(tree.selected, 1);
        assert_eq!(tree.flat[tree.selected].name, "internal");
    }

    #[test]
    fn selected_ws_path_for_file() {
        let tree = make_tree();
        // "exec.go" is at index 2
        let mut t = tree;
        t.selected = 2;
        let ws = t.selected_ws_path().unwrap();
        assert_eq!(ws.as_str(), "internal/exec.go");
    }

    #[test]
    fn selected_ws_path_none_for_dir() {
        let tree = make_tree();
        let mut t = tree;
        t.selected = 0; // "cmd" is a dir
        assert!(t.selected_ws_path().is_none());
    }

    #[test]
    fn ensure_visible_scrolls() {
        let mut tree = make_tree();
        tree.selected = 4; // last item "go.mod"
        tree.ensure_visible(3); // viewport of 3 lines
        assert_eq!(tree.scroll_offset, 2); // 4 - 3 + 1 = 2
    }

    #[test]
    fn scroll_viewport_up_independent_of_selection() {
        let mut tree = make_tree();
        tree.selected = 0;
        tree.scroll_offset = 3;
        tree.scroll_viewport_up(2);
        assert_eq!(tree.scroll_offset, 1);
        assert_eq!(tree.selected, 0); // unchanged
    }

    #[test]
    fn scroll_viewport_down_clamps_to_last_page() {
        let mut tree = make_tree();
        // 5 items, viewport 3 → max offset = 2
        tree.scroll_viewport_down(10, 3);
        assert_eq!(tree.scroll_offset, 2);
    }

    #[test]
    fn clamp_viewport_on_resize() {
        let mut tree = make_tree();
        tree.scroll_offset = 4; // past the end for any viewport
        tree.clamp_viewport(3); // 5 items, viewport 3 → max 2
        assert_eq!(tree.scroll_offset, 2);
    }

    #[test]
    fn move_up_at_top_stays() {
        let mut tree = make_tree();
        tree.selected = 0;
        tree.move_up();
        assert_eq!(tree.selected, 0);
    }

    #[test]
    fn move_down_at_bottom_stays() {
        let mut tree = make_tree();
        tree.selected = tree.flat.len() - 1;
        let last = tree.selected;
        tree.move_down();
        assert_eq!(tree.selected, last);
    }
}
