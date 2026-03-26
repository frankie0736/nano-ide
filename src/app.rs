use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Sidebar,
    Preview,
}

pub enum Action {
    None,
    Quit,
    OpenEditor(PathBuf),
}

/// What the preview pane is showing.
#[derive(Clone, Debug, PartialEq, Eq)]
enum PreviewMode {
    FileContent,
    Diff,
}

/// A single row in side-by-side diff.
pub struct DiffRow {
    pub left: Line<'static>,
    pub right: Line<'static>,
}

pub struct PreviewCache {
    cached_for: Option<WsPath>,
    cached_mode: PreviewMode,
    /// Raw file content (for lazy viewport highlighting).
    pub raw_content: String,
    /// Side-by-side diff rows (only populated when mode is Diff).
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

    /// Always replace diff content — diff can change for the same path after stage/unstage.
    /// Builds side-by-side diff rows.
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

    pub fn force_refresh(&mut self, selection: &Selection, workspace: &Workspace) {
        self.load_file(selection, workspace);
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

/// Git panel state — navigation within the staged/unstaged lists.
pub struct GitPanelState {
    pub selected: usize,
    pub selected_id: Option<(String, bool)>,
    pub commit_message: String,
    pub input_focused: bool,
    pub scroll_offset: usize,
    /// Total display rows including section headers (set by build_git_rows).
    pub total_rows: usize,
    /// Display row of the selected entry (set by build_git_rows).
    pub selected_row: usize,
}

impl GitPanelState {
    pub fn new() -> Self {
        Self {
            selected: 0,
            selected_id: None,
            commit_message: String::new(),
            input_focused: false,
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

    /// Ensure selected_row (in display space) is visible.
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

    /// Clamp scroll_offset after resize.
    pub fn clamp_viewport(&mut self, viewport_height: usize) {
        let max = self.total_rows.saturating_sub(viewport_height);
        if self.scroll_offset > max {
            self.scroll_offset = max;
        }
    }
}

/// A single display row in the git panel.
#[derive(Clone)]
pub enum GitRow {
    Header(String),
    Entry(usize),
}

/// Build the unified display row list, updating total_rows and selected_row.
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
    focus: Focus,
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
    /// Actual list height for git panel (set by renderer, excludes input+button rows)
    pub git_list_height: usize,
    last_git_refresh: Instant,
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
            focus: Focus::Sidebar,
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
        };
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
    pub fn highlight(&self) -> &HighlightAssets {
        &self.highlight
    }

    // --- Git helpers ---

    /// Refresh RepoSnapshot from git2. Call after stage/unstage/commit.
    pub fn refresh_snapshot(&mut self) {
        if let Workspace::GitRepo { ref repo, .. } = self.workspace {
            self.snapshot = git::load_snapshot(repo).ok();
        }
        let entries = self.git_entries();
        self.git_panel.rebind_selection(&entries);
        // Rebuild row projection so selected_row is current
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

    /// Get the combined git entry list: staged first, then unstaged.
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

    /// Stage or unstage the currently selected git entry.
    fn toggle_stage_selected(&mut self) {
        let entries = self.git_entries();
        if let Some(entry) = entries.get(self.git_panel.selected) {
            if let Workspace::GitRepo { ref repo, .. } = self.workspace {
                let result = if entry.is_staged {
                    git::unstage_file(repo, &entry.path)
                } else {
                    git::stage_file(repo, &entry.path)
                };
                if result.is_ok() {
                    self.refresh_snapshot();
                }
            }
        }
    }

    /// Do commit with current message.
    fn do_commit(&mut self) {
        if self.git_panel.commit_message.trim().is_empty() {
            return;
        }
        if let Workspace::GitRepo { ref repo, .. } = self.workspace {
            let msg = self.git_panel.commit_message.clone();
            if git::commit(repo, &msg).is_ok() {
                self.git_panel.commit_message.clear();
                self.refresh_snapshot();
            }
        }
    }

    /// Recompute display row projection and ensure visible. Call after any git selection change.
    fn sync_git_rows_and_visible(&mut self) {
        let entries = self.git_entries();
        build_git_rows(&entries, &mut self.git_panel);
        self.git_panel.ensure_visible(self.git_list_height);
    }

    /// Sync diff preview for git panel's selected entry.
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

    // --- Invariant-preserving mutations ---

    pub fn set_tab(&mut self, tab: SidebarTab) {
        if tab == SidebarTab::Git && !self.workspace.is_git() {
            return;
        }
        let prev = self.active_tab;
        self.active_tab = tab;

        // Sync preview on tab switch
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

    pub fn toggle_focus(&mut self) {
        self.focus = match self.focus {
            Focus::Sidebar => Focus::Preview,
            Focus::Preview => Focus::Sidebar,
        };
    }

    /// Called after returning from $EDITOR. Refreshes preview and git state.
    pub fn on_editor_return(&mut self) {
        // Force preview reload (file may have changed)
        self.preview.force_refresh(&self.selection, &self.workspace);
        // Refresh git snapshot (file changes may affect status)
        self.refresh_snapshot();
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
            // Click on a directory: toggle expand/collapse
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
        // q → quit (not when commit input is focused)
        if key.code == KeyCode::Char('q') && key.modifiers.is_empty() {
            return Action::Quit;
        }

        // If commit input is focused, handle text input
        if self.git_panel.input_focused {
            return self.handle_commit_input(key);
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

        // e → open current selection in $EDITOR
        if key.code == KeyCode::Char('e') && key.modifiers.is_empty() {
            if let Some(ws_path) = self.selection.ws_path() {
                let abs = ws_path.to_absolute(self.workspace.root());
                return Action::OpenEditor(abs);
            }
        }

        match self.focus {
            Focus::Sidebar => self.handle_sidebar_key(key),
            Focus::Preview => self.handle_preview_key(key),
        }
    }

    fn handle_commit_input(&mut self, key: KeyEvent) -> Action {
        match key.code {
            KeyCode::Esc => {
                self.git_panel.input_focused = false;
            }
            KeyCode::Enter => {
                self.git_panel.input_focused = false;
                self.do_commit();
            }
            KeyCode::Backspace => {
                self.git_panel.commit_message.pop();
            }
            KeyCode::Char(c) => {
                self.git_panel.commit_message.push(c);
            }
            _ => {}
        }
        Action::None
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
                KeyCode::Char('s') | KeyCode::Char('u') => {
                    self.toggle_stage_selected();
                }
                KeyCode::Char('c') => {
                    self.git_panel.input_focused = true;
                }
                _ => {}
            },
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

    /// Called on tick events. Auto-refreshes git status every ~2 seconds.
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
                        HitTarget::CommitInput => {
                            self.git_panel.input_focused = true;
                        }
                        HitTarget::CommitButton => {
                            self.do_commit();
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

/// A single entry in the git panel list.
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
        assert!(app.selection().ws_path().is_some());
        assert_eq!(app.selection().ws_path().unwrap().as_str(), "hello.txt");
    }

    #[test]
    fn git_entries_empty_for_plain_dir() {
        let app = plain_dir_app();
        assert!(app.git_entries().is_empty());
    }
}
