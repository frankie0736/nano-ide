use crossterm::event::{KeyCode, KeyEvent, MouseButton, MouseEvent, MouseEventKind};
use ratatui::text::Line;
use std::path::PathBuf;
use std::time::Instant;

use crate::files;
use crate::git;
use crate::highlight::HighlightAssets;
use crate::model::file_tree::FileTree;
use crate::model::repo_snapshot::RepoSnapshot;
use crate::model::selection::{Selection, WsPath};
use crate::model::workspace::Workspace;
use crate::ui::hit::{HitMap, HitTarget, Pane};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarTab {
    Explorer,
    Git,
}

pub enum Action {
    None,
    Quit,
    RevealInFinder(PathBuf),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum PreviewMode {
    FileContent,
    Diff,
}

pub struct DiffRow {
    pub left: Line<'static>,
    pub right: Line<'static>,
}

pub struct PreviewCache {
    cached_for: Option<WsPath>,
    cached_mode: PreviewMode,
    pub raw_content: String,
    pub diff_rows: Vec<DiffRow>,
    pub scroll: usize,
    pub total_lines: usize,
}

impl PreviewCache {
    pub fn empty() -> Self {
        Self {
            cached_for: None,
            cached_mode: PreviewMode::FileContent,
            raw_content: String::new(),
            diff_rows: Vec::new(),
            scroll: 0,
            total_lines: 0,
        }
    }

    pub fn update_file_content(&mut self, selection: &Selection, workspace: &Workspace) {
        let current = selection.ws_path();
        let cached = self.cached_for.as_ref();
        if current == cached && self.cached_mode == PreviewMode::FileContent {
            return;
        }
        self.load_file(selection, workspace);
    }

    pub fn load_diff(&mut self, ws_path: &WsPath, diff_text: &str) {
        use crate::theme::Theme as T;
        use ratatui::style::Style;
        use ratatui::text::Span;

        let mut rows: Vec<DiffRow> = Vec::new();
        let mut left_buf: Vec<&str> = Vec::new();
        let mut right_buf: Vec<&str> = Vec::new();

        let flush =
            |left_buf: &mut Vec<&str>, right_buf: &mut Vec<&str>, rows: &mut Vec<DiffRow>| {
                let max_len = left_buf.len().max(right_buf.len());
                for i in 0..max_len {
                    let left = if i < left_buf.len() {
                        Line::from(Span::styled(
                            left_buf[i].to_string(),
                            Style::default().fg(T::RED),
                        ))
                    } else {
                        Line::raw("")
                    };
                    let right = if i < right_buf.len() {
                        Line::from(Span::styled(
                            right_buf[i].to_string(),
                            Style::default().fg(T::GREEN),
                        ))
                    } else {
                        Line::raw("")
                    };
                    rows.push(DiffRow { left, right });
                }
                left_buf.clear();
                right_buf.clear();
            };

        for line in diff_text.lines() {
            if line.starts_with("@@")
                || line.starts_with("===")
                || line.starts_with("diff ")
                || line.starts_with("index ")
                || line.starts_with("---")
                || line.starts_with("+++")
            {
                flush(&mut left_buf, &mut right_buf, &mut rows);
                rows.push(DiffRow {
                    left: Line::from(Span::styled(line.to_string(), Style::default().fg(T::BLUE))),
                    right: Line::raw(""),
                });
            } else if let Some(content) = line.strip_prefix('-') {
                left_buf.push(content);
            } else if let Some(content) = line.strip_prefix('+') {
                right_buf.push(content);
            } else {
                flush(&mut left_buf, &mut right_buf, &mut rows);
                let text = line.strip_prefix(' ').unwrap_or(line);
                rows.push(DiffRow {
                    left: Line::raw(text.to_string()),
                    right: Line::raw(text.to_string()),
                });
            }
        }
        flush(&mut left_buf, &mut right_buf, &mut rows);

        self.total_lines = rows.len();
        self.diff_rows = rows;
        self.raw_content.clear();
        self.cached_for = Some(ws_path.clone());
        self.cached_mode = PreviewMode::Diff;
        self.scroll = 0;
    }

    fn load_file(&mut self, selection: &Selection, workspace: &Workspace) {
        match selection.ws_path() {
            Some(ws_path) => {
                let abs = ws_path.to_absolute(workspace.root());
                match files::read_file(&abs) {
                    Ok(content) => {
                        self.total_lines = content.lines().count();
                        self.raw_content = content;
                        self.cached_for = Some(ws_path.clone());
                        self.cached_mode = PreviewMode::FileContent;
                        self.scroll = 0;
                    }
                    Err(e) => {
                        self.raw_content = format!("Error reading file: {}", e);
                        self.total_lines = 1;
                        self.cached_for = Some(ws_path.clone());
                        self.cached_mode = PreviewMode::FileContent;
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

    pub fn clamp_scroll(&mut self, viewport_height: usize) {
        let max = self.total_lines.saturating_sub(viewport_height);
        if self.scroll > max {
            self.scroll = max;
        }
    }

    pub fn is_diff(&self) -> bool {
        self.cached_mode == PreviewMode::Diff
    }
}

pub struct GitPanelState {
    pub selected: usize,
    pub selected_id: Option<(String, bool)>,
    pub scroll_offset: usize,
    pub total_rows: usize,
    pub selected_row: usize,
}

impl GitPanelState {
    pub fn new() -> Self {
        Self {
            selected: 0,
            selected_id: None,
            scroll_offset: 0,
            total_rows: 0,
            selected_row: 0,
        }
    }

    pub fn rebind_selection(&mut self, entries: &[GitPanelEntry]) {
        if let Some(ref id) = self.selected_id {
            if let Some(idx) = entries
                .iter()
                .position(|e| e.path == id.0 && e.is_staged == id.1)
            {
                self.selected = idx;
                return;
            }
            if let Some(idx) = entries.iter().position(|e| e.path == id.0) {
                self.selected = idx;
                self.selected_id = Some((entries[idx].path.clone(), entries[idx].is_staged));
                return;
            }
        }
        if !entries.is_empty() {
            self.selected = self.selected.min(entries.len() - 1);
            self.selected_id = Some((
                entries[self.selected].path.clone(),
                entries[self.selected].is_staged,
            ));
        } else {
            self.selected = 0;
            self.selected_id = None;
        }
    }

    pub fn ensure_visible(&mut self, viewport_height: usize) {
        if viewport_height == 0 {
            return;
        }
        if self.selected_row < self.scroll_offset {
            self.scroll_offset = self.selected_row;
        } else if self.selected_row >= self.scroll_offset + viewport_height {
            self.scroll_offset = self.selected_row - viewport_height + 1;
        }
    }

    pub fn clamp_viewport(&mut self, viewport_height: usize) {
        let max = self.total_rows.saturating_sub(viewport_height);
        if self.scroll_offset > max {
            self.scroll_offset = max;
        }
    }
}

#[derive(Clone)]
pub enum GitRow {
    Header(String),
    Entry(usize),
}

pub fn build_git_rows(entries: &[GitPanelEntry], state: &mut GitPanelState) -> Vec<GitRow> {
    let mut rows = Vec::new();
    let staged: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| e.is_staged)
        .map(|(i, _)| i)
        .collect();
    if !staged.is_empty() {
        rows.push(GitRow::Header(format!("Staged ({})", staged.len())));
        for i in staged {
            rows.push(GitRow::Entry(i));
        }
    }
    let unstaged: Vec<usize> = entries
        .iter()
        .enumerate()
        .filter(|(_, e)| !e.is_staged)
        .map(|(i, _)| i)
        .collect();
    if !unstaged.is_empty() {
        rows.push(GitRow::Header(format!("Changes ({})", unstaged.len())));
        for i in unstaged {
            rows.push(GitRow::Entry(i));
        }
    }
    state.total_rows = rows.len();
    state.selected_row = rows
        .iter()
        .position(|r| matches!(r, GitRow::Entry(i) if *i == state.selected))
        .unwrap_or(0);
    rows
}

pub struct App {
    active_tab: SidebarTab,
    workspace: Workspace,
    selection: Selection,
    hit_map: HitMap,
    file_tree: FileTree,
    preview: PreviewCache,
    highlight: HighlightAssets,
    pub snapshot: Option<RepoSnapshot>,
    pub git_panel: GitPanelState,
    pub preview_viewport_height: usize,
    pub sidebar_viewport_height: usize,
    pub git_list_height: usize,
    last_git_refresh: Instant,
    /// Sidebar width as percentage (10..=60).
    pub sidebar_pct: u16,
}

impl App {
    pub fn new(workspace: Workspace, file_tree: FileTree, highlight: HighlightAssets) -> Self {
        let snapshot = if let Workspace::GitRepo { ref repo, .. } = workspace {
            git::load_snapshot(repo).ok()
        } else {
            None
        };

        let mut app = Self {
            active_tab: SidebarTab::Explorer,
            workspace,
            selection: Selection::None,
            hit_map: HitMap::default(),
            file_tree,
            preview: PreviewCache::empty(),
            highlight,
            snapshot,
            git_panel: GitPanelState::new(),
            preview_viewport_height: 40,
            sidebar_viewport_height: 40,
            git_list_height: 40,
            last_git_refresh: Instant::now(),
            sidebar_pct: 30,
        };
        app.sync_selection_from_tree();
        app
    }

    pub fn active_tab(&self) -> SidebarTab {
        self.active_tab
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
    pub fn highlight(&self) -> &HighlightAssets {
        &self.highlight
    }

    pub fn refresh_snapshot(&mut self) {
        if let Workspace::GitRepo { ref repo, .. } = self.workspace {
            self.snapshot = git::load_snapshot(repo).ok();
        }
        let entries = self.git_entries();
        self.git_panel.rebind_selection(&entries);
        build_git_rows(&entries, &mut self.git_panel);
        self.git_panel.ensure_visible(self.git_list_height);

        if self.active_tab == SidebarTab::Git {
            if entries.is_empty() {
                self.selection = Selection::None;
                self.preview = PreviewCache::empty();
            } else {
                self.sync_git_preview();
            }
        }
    }

    pub fn git_entries(&self) -> Vec<GitPanelEntry> {
        let snap = match &self.snapshot {
            Some(s) => s,
            None => return vec![],
        };
        let mut entries = Vec::new();
        for (path, status) in snap.staged_entries() {
            entries.push(GitPanelEntry {
                path,
                status,
                is_staged: true,
            });
        }
        for (path, status) in snap.unstaged_entries() {
            entries.push(GitPanelEntry {
                path,
                status,
                is_staged: false,
            });
        }
        entries
    }

    fn sync_git_rows_and_visible(&mut self) {
        let entries = self.git_entries();
        build_git_rows(&entries, &mut self.git_panel);
        self.git_panel.ensure_visible(self.git_list_height);
    }

    fn sync_git_preview(&mut self) {
        let entries = self.git_entries();
        if let Some(entry) = entries.get(self.git_panel.selected) {
            let ws_path = match WsPath::new(&entry.path) {
                Ok(p) => p,
                Err(_) => return,
            };
            if let Workspace::GitRepo { ref repo, .. } = self.workspace {
                let diff_result = if entry.is_staged {
                    git::get_staged_diff(repo, &entry.path)
                } else {
                    git::get_diff(repo, &entry.path)
                };
                if let Ok(diff_text) = diff_result {
                    self.selection = Selection::File(ws_path.clone());
                    self.preview.load_diff(&ws_path, &diff_text);
                }
            }
        }
    }

    pub fn set_tab(&mut self, tab: SidebarTab) {
        if tab == SidebarTab::Git && !self.workspace.is_git() {
            return;
        }
        let prev = self.active_tab;
        self.active_tab = tab;
        if prev != tab {
            match tab {
                SidebarTab::Explorer => self.sync_selection_from_tree(),
                SidebarTab::Git => {
                    self.refresh_snapshot();
                    self.sync_git_preview();
                }
            }
        }
    }

    fn sync_selection_from_tree(&mut self) {
        let new_sel = match self.file_tree.selected_ws_path() {
            Some(ws) => Selection::File(ws),
            None => Selection::None,
        };
        if new_sel != self.selection {
            self.selection = new_sel;
        }
        self.file_tree.ensure_visible(self.sidebar_viewport_height);
        self.preview
            .update_file_content(&self.selection, &self.workspace);
    }

    pub fn select_tree_entry(&mut self, index: usize) {
        if index < self.file_tree.flat.len() {
            self.file_tree.selected = index;
            if self.file_tree.flat[index].kind == crate::model::file_tree::NodeKind::Dir {
                self.file_tree.toggle_selected();
            }
            self.sync_selection_from_tree();
        }
    }

    pub fn select_git_entry(&mut self, index: usize) {
        let entries = self.git_entries();
        if index < entries.len() {
            self.git_panel.selected = index;
            self.git_panel.selected_id =
                Some((entries[index].path.clone(), entries[index].is_staged));
            self.sync_git_rows_and_visible();
            self.sync_git_preview();
        }
    }

    pub fn handle_key(&mut self, key: KeyEvent) -> Action {
        if key.code == KeyCode::Char('q') && key.modifiers.is_empty() {
            return Action::Quit;
        }

        if key.modifiers.is_empty() {
            match key.code {
                KeyCode::Char('e') => {
                    self.set_tab(SidebarTab::Explorer);
                    return Action::None;
                }
                KeyCode::Char('g') => {
                    self.set_tab(SidebarTab::Git);
                    return Action::None;
                }
                KeyCode::Char('r') => {
                    if let Some(ws_path) = self.selection.ws_path() {
                        let abs = ws_path.to_absolute(self.workspace.root());
                        return Action::RevealInFinder(abs);
                    }
                }
                KeyCode::Char('[') => {
                    self.sidebar_pct = self.sidebar_pct.saturating_sub(5).max(10);
                    return Action::None;
                }
                KeyCode::Char(']') => {
                    self.sidebar_pct = (self.sidebar_pct + 5).min(60);
                    return Action::None;
                }
                _ => {}
            }
        }

        self.handle_sidebar_key(key)
    }

    fn handle_sidebar_key(&mut self, key: KeyEvent) -> Action {
        match self.active_tab {
            SidebarTab::Explorer => match key.code {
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
            },
            SidebarTab::Git => match key.code {
                KeyCode::Up => {
                    if self.git_panel.selected > 0 {
                        self.git_panel.selected -= 1;
                        let entries = self.git_entries();
                        self.git_panel.selected_id = entries
                            .get(self.git_panel.selected)
                            .map(|e| (e.path.clone(), e.is_staged));
                        self.sync_git_rows_and_visible();
                        self.sync_git_preview();
                    }
                }
                KeyCode::Down => {
                    let len = self.git_entries().len();
                    if self.git_panel.selected + 1 < len {
                        self.git_panel.selected += 1;
                        let entries = self.git_entries();
                        self.git_panel.selected_id = entries
                            .get(self.git_panel.selected)
                            .map(|e| (e.path.clone(), e.is_staged));
                        self.sync_git_rows_and_visible();
                        self.sync_git_preview();
                    }
                }
                _ => {}
            },
        }
        Action::None
    }

    pub fn tick(&mut self) {
        if self.workspace.is_git() && self.last_git_refresh.elapsed().as_secs() >= 2 {
            self.refresh_snapshot();
            self.last_git_refresh = Instant::now();
        }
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
                        HitTarget::GitEntry(index) => {
                            self.select_git_entry(index);
                        }
                        HitTarget::Pane(Pane::Sidebar) => {}
                        HitTarget::Pane(Pane::Preview) => {}
                    }
                }
            }
            MouseEventKind::ScrollUp => match self.hit_map.hit_pane(mouse.column, mouse.row) {
                Some(Pane::Sidebar) => match self.active_tab {
                    SidebarTab::Explorer => {
                        self.file_tree.scroll_viewport_up(3);
                    }
                    SidebarTab::Git => {
                        self.git_panel.scroll_offset =
                            self.git_panel.scroll_offset.saturating_sub(3);
                    }
                },
                _ => {
                    self.preview.scroll_up(3);
                }
            },
            MouseEventKind::ScrollDown => match self.hit_map.hit_pane(mouse.column, mouse.row) {
                Some(Pane::Sidebar) => match self.active_tab {
                    SidebarTab::Explorer => {
                        self.file_tree
                            .scroll_viewport_down(3, self.sidebar_viewport_height);
                    }
                    SidebarTab::Git => {
                        let max = self
                            .git_panel
                            .total_rows
                            .saturating_sub(self.git_list_height);
                        self.git_panel.scroll_offset = (self.git_panel.scroll_offset + 3).min(max);
                    }
                },
                _ => {
                    self.preview.scroll_down(3, vh);
                }
            },
            _ => {}
        }
        Action::None
    }
}

pub struct GitPanelEntry {
    pub path: String,
    pub status: crate::model::repo_snapshot::FileStatus,
    pub is_staged: bool,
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
    fn new_app_starts_on_explorer() {
        let app = plain_dir_app();
        assert_eq!(app.active_tab(), SidebarTab::Explorer);
    }

    #[test]
    fn constructor_syncs_selection_when_first_entry_is_file() {
        let app = app_with_file();
        assert!(app.selection().ws_path().is_some());
        assert_eq!(app.selection().ws_path().unwrap().as_str(), "hello.txt");
    }

    #[test]
    fn git_entries_empty_for_plain_dir() {
        let app = plain_dir_app();
        assert!(app.git_entries().is_empty());
    }

    #[test]
    fn e_key_switches_to_explorer() {
        let mut app = plain_dir_app();
        app.active_tab = SidebarTab::Git; // force (even though invalid for plain, test the handler)
        let key = KeyEvent::from(KeyCode::Char('e'));
        app.handle_key(key);
        assert_eq!(app.active_tab(), SidebarTab::Explorer);
    }

    #[test]
    fn g_key_ignored_for_plain_dir() {
        let mut app = plain_dir_app();
        let key = KeyEvent::from(KeyCode::Char('g'));
        app.handle_key(key);
        assert_eq!(app.active_tab(), SidebarTab::Explorer);
    }

    #[test]
    fn r_key_returns_reveal_action() {
        let mut app = app_with_file();
        // selection is "hello.txt" from constructor sync
        let key = KeyEvent::from(KeyCode::Char('r'));
        let action = app.handle_key(key);
        assert!(matches!(action, Action::RevealInFinder(_)));
    }

    #[test]
    fn r_key_noop_when_no_selection() {
        let mut app = plain_dir_app();
        let key = KeyEvent::from(KeyCode::Char('r'));
        let action = app.handle_key(key);
        assert!(matches!(action, Action::None));
    }

    #[test]
    fn bracket_keys_adjust_sidebar_width() {
        let mut app = plain_dir_app();
        assert_eq!(app.sidebar_pct, 30);

        let key_expand = KeyEvent::from(KeyCode::Char(']'));
        app.handle_key(key_expand);
        assert_eq!(app.sidebar_pct, 35);

        let key_shrink = KeyEvent::from(KeyCode::Char('['));
        app.handle_key(key_shrink);
        assert_eq!(app.sidebar_pct, 30);
    }

    #[test]
    fn sidebar_width_clamps_to_bounds() {
        let mut app = plain_dir_app();
        // Shrink to minimum
        for _ in 0..20 {
            app.handle_key(KeyEvent::from(KeyCode::Char('[')));
        }
        assert_eq!(app.sidebar_pct, 10);

        // Expand to maximum
        for _ in 0..20 {
            app.handle_key(KeyEvent::from(KeyCode::Char(']')));
        }
        assert_eq!(app.sidebar_pct, 60);
    }

    #[test]
    fn q_key_quits() {
        let mut app = plain_dir_app();
        let key = KeyEvent::from(KeyCode::Char('q'));
        let action = app.handle_key(key);
        assert!(matches!(action, Action::Quit));
    }

    // --- GitPanelState tests ---

    fn make_entries() -> Vec<GitPanelEntry> {
        use crate::model::repo_snapshot::FileStatus;
        vec![
            GitPanelEntry {
                path: "a.rs".into(),
                status: FileStatus::Added,
                is_staged: true,
            },
            GitPanelEntry {
                path: "b.rs".into(),
                status: FileStatus::Modified,
                is_staged: false,
            },
            GitPanelEntry {
                path: "a.rs".into(),
                status: FileStatus::Modified,
                is_staged: false,
            },
        ]
    }

    #[test]
    fn rebind_selection_by_path_and_staged() {
        let entries = make_entries();
        let mut state = GitPanelState::new();
        // Select unstaged a.rs (index 2)
        state.selected = 2;
        state.selected_id = Some(("a.rs".into(), false));
        state.rebind_selection(&entries);
        assert_eq!(state.selected, 2); // still unstaged a.rs
    }

    #[test]
    fn rebind_selection_clamps_on_disappear() {
        let entries = make_entries();
        let mut state = GitPanelState::new();
        state.selected = 5; // out of range
        state.selected_id = Some(("gone.rs".into(), false));
        state.rebind_selection(&entries);
        assert_eq!(state.selected, 2); // clamped to last
    }

    #[test]
    fn rebind_selection_empty_entries() {
        let mut state = GitPanelState::new();
        state.selected = 3;
        state.selected_id = Some(("a.rs".into(), false));
        state.rebind_selection(&[]);
        assert_eq!(state.selected, 0);
        assert!(state.selected_id.is_none());
    }

    #[test]
    fn git_panel_ensure_visible() {
        let mut state = GitPanelState::new();
        state.selected_row = 10;
        state.scroll_offset = 0;
        state.ensure_visible(5);
        assert_eq!(state.scroll_offset, 6); // 10 - 5 + 1
    }

    #[test]
    fn git_panel_clamp_viewport() {
        let mut state = GitPanelState::new();
        state.total_rows = 8;
        state.scroll_offset = 7;
        state.clamp_viewport(5); // max = 8 - 5 = 3
        assert_eq!(state.scroll_offset, 3);
    }

    #[test]
    fn build_git_rows_includes_headers() {
        let entries = make_entries();
        let mut state = GitPanelState::new();
        let rows = build_git_rows(&entries, &mut state);
        // 1 staged header + 1 staged entry + 1 unstaged header + 2 unstaged entries = 5
        assert_eq!(rows.len(), 5);
        assert_eq!(state.total_rows, 5);
    }

    // --- PreviewCache tests ---

    #[test]
    fn preview_scroll_clamps() {
        let mut cache = PreviewCache::empty();
        cache.total_lines = 100;
        cache.scroll = 90;
        cache.clamp_scroll(20); // max = 80
        assert_eq!(cache.scroll, 80);
    }

    #[test]
    fn preview_scroll_down_respects_viewport() {
        let mut cache = PreviewCache::empty();
        cache.total_lines = 50;
        cache.scroll_down(100, 20); // max = 30
        assert_eq!(cache.scroll, 30);
    }

    #[test]
    fn preview_scroll_up_floors_at_zero() {
        let mut cache = PreviewCache::empty();
        cache.scroll = 3;
        cache.scroll_up(10);
        assert_eq!(cache.scroll, 0);
    }
}
