use crate::model::repo_snapshot::FileStatus;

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

pub struct GitPanelEntry {
    pub path: String,
    pub status: FileStatus,
    pub is_staged: bool,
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
