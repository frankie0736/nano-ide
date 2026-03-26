use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::text::Line;

use crate::files;
use crate::highlight::HighlightAssets;
use crate::model::file_tree::FileTree;
use crate::model::selection::{Selection, WsPath};
use crate::model::workspace::Workspace;
use crate::ui::hit::{HitMap, HitTarget, Pane};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarTab {
    Explorer,
    Git,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Preview,
}

/// Side effects requested by update(), executed by the main loop.
pub enum Action {
    None,
    Quit,
}

/// Cached preview content, invalidated when selection changes or on explicit refresh.
pub struct PreviewCache {
    cached_for: Option<WsPath>,
    pub lines: Vec<Line<'static>>,
    pub scroll: usize,
    pub total_lines: usize,
}

impl PreviewCache {
    pub fn empty() -> Self {
        Self {
            cached_for: None,
            lines: Vec::new(),
            scroll: 0,
            total_lines: 0,
        }
    }

    pub fn update_if_needed(
        &mut self,
        selection: &Selection,
        workspace: &Workspace,
        assets: &HighlightAssets,
    ) {
        let current = selection.ws_path();
        let cached = self.cached_for.as_ref();

        if current == cached {
            return;
        }

        self.load(selection, workspace, assets);
    }

    /// Force reload from disk (used after external editor returns).
    pub fn force_refresh(
        &mut self,
        selection: &Selection,
        workspace: &Workspace,
        assets: &HighlightAssets,
    ) {
        self.load(selection, workspace, assets);
    }

    fn load(&mut self, selection: &Selection, workspace: &Workspace, assets: &HighlightAssets) {
        match selection.ws_path() {
            Some(ws_path) => {
                let abs = ws_path.to_absolute(workspace.root());
                match files::read_file(&abs) {
                    Ok(content) => {
                        self.lines = assets.highlight(&content, ws_path.as_str());
                        self.total_lines = self.lines.len();
                        self.cached_for = Some(ws_path.clone());
                        self.scroll = 0;
                    }
                    Err(e) => {
                        self.lines = vec![Line::raw(format!("Error reading file: {}", e))];
                        self.total_lines = 1;
                        self.cached_for = Some(ws_path.clone());
                        self.scroll = 0;
                    }
                }
            }
            None => {
                *self = Self::empty();
            }
        }
    }

    pub fn scroll_up(&mut self, lines: usize) {
        self.scroll = self.scroll.saturating_sub(lines);
    }

    pub fn scroll_down(&mut self, lines: usize, viewport_height: usize) {
        let max = self.total_lines.saturating_sub(viewport_height);
        self.scroll = (self.scroll + lines).min(max);
    }

    /// Clamp scroll to valid range for current viewport height.
    pub fn clamp_scroll(&mut self, viewport_height: usize) {
        let max = self.total_lines.saturating_sub(viewport_height);
        if self.scroll > max {
            self.scroll = max;
        }
    }
}

pub struct App {
    active_tab: SidebarTab,
    focus: Focus,
    workspace: Workspace,
    selection: Selection,
    hit_map: HitMap,
    file_tree: FileTree,
    preview: PreviewCache,
    highlight: HighlightAssets,
    /// Set by the renderer each frame so scroll clamping uses real dimensions.
    pub preview_viewport_height: usize,
    pub sidebar_viewport_height: usize,
}

impl App {
    pub fn new(workspace: Workspace, file_tree: FileTree, highlight: HighlightAssets) -> Self {
        let mut app = Self {
            active_tab: SidebarTab::Explorer,
            focus: Focus::Sidebar,
            workspace,
            selection: Selection::None,
            hit_map: HitMap::default(),
            file_tree,
            preview: PreviewCache::empty(),
            highlight,
            preview_viewport_height: 40,
            sidebar_viewport_height: 40,
        };
        // Sync selection from tree on construction so initial state is consistent
        app.sync_selection_from_tree();
        app
    }

    // --- Getters ---
    pub fn active_tab(&self) -> SidebarTab {
        self.active_tab
    }

    pub fn focus(&self) -> Focus {
        self.focus
    }

    pub fn workspace(&self) -> &Workspace {
        &self.workspace
    }

    pub fn selection(&self) -> &Selection {
        &self.selection
    }

    pub fn hit_map_mut(&mut self) -> &mut HitMap {
        &mut self.hit_map
    }

    pub fn file_tree(&self) -> &FileTree {
        &self.file_tree
    }

    pub fn file_tree_mut(&mut self) -> &mut FileTree {
        &mut self.file_tree
    }

    pub fn preview(&self) -> &PreviewCache {
        &self.preview
    }

    pub fn preview_mut(&mut self) -> &mut PreviewCache {
        &mut self.preview
    }

    // --- Invariant-preserving mutations ---

    pub fn set_tab(&mut self, tab: SidebarTab) {
        if tab == SidebarTab::Git && !self.workspace.is_git() {
            return;
        }
        self.active_tab = tab;
    }

    pub fn toggle_focus(&mut self) {
        self.focus = match self.focus {
            Focus::Sidebar => Focus::Preview,
            Focus::Preview => Focus::Sidebar,
        };
    }

    /// Update selection from file tree's current position.
    /// This is the bridge: tree selection → Selection → preview derivation.
    fn sync_selection_from_tree(&mut self) {
        let new_sel = match self.file_tree.selected_ws_path() {
            Some(ws) => Selection::File(ws),
            None => Selection::None,
        };
        if new_sel != self.selection {
            self.selection = new_sel;
        }
        // Ensure selected row is visible after selection change
        self.file_tree.ensure_visible(self.sidebar_viewport_height);
        self.preview.update_if_needed(&self.selection, &self.workspace, &self.highlight);
    }

    /// Select a tree entry by flat index (from mouse click).
    pub fn select_tree_entry(&mut self, index: usize) {
        if index < self.file_tree.flat.len() {
            self.file_tree.selected = index;
            self.sync_selection_from_tree();
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Action {
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && (key.code == KeyCode::Char('q') || key.code == KeyCode::Char('Q'))
        {
            return Action::Quit;
        }

        if key.modifiers.contains(KeyModifiers::CONTROL) {
            match key.code {
                KeyCode::Char('1') => {
                    self.set_tab(SidebarTab::Explorer);
                    return Action::None;
                }
                KeyCode::Char('2') => {
                    self.set_tab(SidebarTab::Git);
                    return Action::None;
                }
                _ => {}
            }
        }

        if key.code == KeyCode::Tab {
            self.toggle_focus();
            return Action::None;
        }

        match self.focus {
            Focus::Sidebar => self.handle_sidebar_key(key),
            Focus::Preview => self.handle_preview_key(key),
        }
    }

    fn handle_sidebar_key(&mut self, key: KeyEvent) -> Action {
        match self.active_tab {
            SidebarTab::Explorer => {
                match key.code {
                    KeyCode::Up => {
                        self.file_tree.move_up();
                        self.sync_selection_from_tree();
                    }
                    KeyCode::Down => {
                        self.file_tree.move_down();
                        self.sync_selection_from_tree();
                    }
                    KeyCode::Left => {
                        self.file_tree.collapse_or_parent();
                        self.sync_selection_from_tree();
                    }
                    KeyCode::Right => {
                        self.file_tree.expand_or_enter();
                        self.sync_selection_from_tree();
                    }
                    KeyCode::Enter => {
                        self.file_tree.toggle_selected();
                        self.sync_selection_from_tree();
                    }
                    _ => {}
                }
            }
            SidebarTab::Git => {
                // Phase 4
            }
        }
        Action::None
    }

    fn handle_preview_key(&mut self, key: KeyEvent) -> Action {
        let vh = self.preview_viewport_height;
        match key.code {
            KeyCode::Up => self.preview.scroll_up(1),
            KeyCode::Down => self.preview.scroll_down(1, vh),
            KeyCode::PageUp => self.preview.scroll_up(vh),
            KeyCode::PageDown => self.preview.scroll_down(vh, vh),
            _ => {}
        }
        Action::None
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) -> Action {
        let vh = self.preview_viewport_height;
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                if let Some(target) = self.hit_map.hit_test(mouse.column, mouse.row).cloned() {
                    match target {
                        HitTarget::SidebarTab(tab) => {
                            self.set_tab(tab);
                        }
                        HitTarget::TreeEntry(index) => {
                            self.select_tree_entry(index);
                        }
                        HitTarget::Pane(Pane::Sidebar) => {
                            self.focus = Focus::Sidebar;
                        }
                        HitTarget::Pane(Pane::Preview) => {
                            self.focus = Focus::Preview;
                        }
                    }
                }
            }
            MouseEventKind::ScrollUp => {
                match self.hit_map.hit_pane(mouse.column, mouse.row) {
                    Some(Pane::Sidebar) => {
                        // Scroll sidebar viewport without changing selection
                        self.file_tree.scroll_viewport_up(3);
                    }
                    _ => {
                        self.preview.scroll_up(3);
                    }
                }
            }
            MouseEventKind::ScrollDown => {
                match self.hit_map.hit_pane(mouse.column, mouse.row) {
                    Some(Pane::Sidebar) => {
                        self.file_tree.scroll_viewport_down(3, self.sidebar_viewport_height);
                    }
                    _ => {
                        self.preview.scroll_down(3, vh);
                    }
                }
            }
            _ => {}
        }
        Action::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::file_tree::{FileNode, NodeKind};
    use std::path::PathBuf;

    fn plain_dir_app() -> App {
        let ws = Workspace::PlainDir {
            root: PathBuf::from("/tmp/test"),
        };
        let root = FileNode {
            name: "test".into(),
            path: "/tmp/test".into(),
            ws_path: "".into(),
            kind: NodeKind::Dir,
            expanded: true,
            children: vec![],
        };
        let tree = FileTree::new(root);
        App::new(ws, tree, HighlightAssets::new())
    }

    fn app_with_file() -> App {
        let ws = Workspace::PlainDir {
            root: PathBuf::from("/tmp/test"),
        };
        let root = FileNode {
            name: "test".into(),
            path: "/tmp/test".into(),
            ws_path: "".into(),
            kind: NodeKind::Dir,
            expanded: true,
            children: vec![FileNode {
                name: "hello.txt".into(),
                path: "/tmp/test/hello.txt".into(),
                ws_path: "hello.txt".into(),
                kind: NodeKind::File,
                expanded: false,
                children: vec![],
            }],
        };
        let tree = FileTree::new(root);
        App::new(ws, tree, HighlightAssets::new())
    }

    #[test]
    fn plain_dir_cannot_set_git_tab() {
        let mut app = plain_dir_app();
        app.set_tab(SidebarTab::Git);
        assert_eq!(app.active_tab(), SidebarTab::Explorer);
    }

    #[test]
    fn ctrl_2_ignored_for_plain_dir() {
        let mut app = plain_dir_app();
        let key = KeyEvent::new(KeyCode::Char('2'), KeyModifiers::CONTROL);
        app.handle_key(key);
        assert_eq!(app.active_tab(), SidebarTab::Explorer);
    }

    #[test]
    fn new_app_starts_on_explorer() {
        let app = plain_dir_app();
        assert_eq!(app.active_tab(), SidebarTab::Explorer);
        assert_eq!(app.focus(), Focus::Sidebar);
    }

    #[test]
    fn constructor_syncs_selection_when_first_entry_is_file() {
        let app = app_with_file();
        // First flat entry is "hello.txt" (a file), so selection should be populated
        assert!(app.selection().ws_path().is_some());
        assert_eq!(app.selection().ws_path().unwrap().as_str(), "hello.txt");
    }
}
