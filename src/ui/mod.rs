use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, Paragraph, Tabs},
};

use crate::app::{App, Focus, SidebarTab};
use crate::model::file_tree::NodeKind;
use crate::ui::hit::{HitTarget, Pane};

pub mod hit;

pub fn draw(frame: &mut Frame, app: &mut App) {
    app.hit_map_mut().clear();

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(1), Constraint::Length(1)])
        .split(frame.area());

    let body = chunks[0];
    let statusbar_rect = chunks[1];

    let body_chunks = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(30), Constraint::Percentage(70)])
        .split(body);

    let sidebar_rect = body_chunks[0];
    let preview_rect = body_chunks[1];

    // Register pane-level hit targets FIRST (lowest priority, base layer)
    app.hit_map_mut().push(sidebar_rect, HitTarget::Pane(Pane::Sidebar));
    app.hit_map_mut().push(preview_rect, HitTarget::Pane(Pane::Preview));

    draw_sidebar(frame, app, sidebar_rect);
    draw_preview(frame, app, preview_rect);
    draw_statusbar(frame, app, statusbar_rect);
}

fn draw_sidebar(frame: &mut Frame, app: &mut App, area: Rect) {
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(2), Constraint::Min(1)])
        .split(area);

    let tab_area = chunks[0];
    let content_area = chunks[1];

    // Tab bar
    let titles: Vec<Span> = if app.workspace().is_git() {
        vec![Span::raw(" Explorer "), Span::raw(" Git ")]
    } else {
        vec![Span::raw(" Explorer ")]
    };

    let selected_idx = match app.active_tab() {
        SidebarTab::Explorer => 0,
        SidebarTab::Git => 1,
    };

    let tabs = Tabs::new(titles)
        .select(selected_idx)
        .highlight_style(Style::default().fg(Color::Cyan));

    frame.render_widget(tabs, tab_area);

    // Register tab hit targets (on top of pane)
    if app.workspace().is_git() {
        let half = tab_area.width / 2;
        app.hit_map_mut().push(
            Rect::new(tab_area.x, tab_area.y, half, tab_area.height),
            HitTarget::SidebarTab(SidebarTab::Explorer),
        );
        app.hit_map_mut().push(
            Rect::new(tab_area.x + half, tab_area.y, tab_area.width - half, tab_area.height),
            HitTarget::SidebarTab(SidebarTab::Git),
        );
    }

    match app.active_tab() {
        SidebarTab::Explorer => draw_explorer(frame, app, content_area),
        SidebarTab::Git => draw_git_placeholder(frame, app, content_area),
    }
}

fn draw_explorer(frame: &mut Frame, app: &mut App, area: Rect) {
    let focus_style = if matches!(app.focus(), Focus::Sidebar) {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(focus_style)
        .title(" Explorer ");

    let inner = block.inner(area);
    frame.render_widget(block, area);

    let viewport_height = inner.height as usize;
    // Do NOT call ensure_visible here — it's called after selection-changing actions only
    // Store viewport height and clamp scroll for resize safety
    app.sidebar_viewport_height = viewport_height;
    app.file_tree_mut().clamp_viewport(viewport_height);

    // Collect rendering data (immutable borrow scope)
    let (items, hit_entries): (Vec<ListItem>, Vec<(Rect, usize)>) = {
        let tree = app.file_tree();
        let scroll = tree.scroll_offset;
        let selected = tree.selected;

        let items: Vec<ListItem> = tree
            .flat
            .iter()
            .enumerate()
            .skip(scroll)
            .take(viewport_height)
            .map(|(i, entry)| {
                let indent = "  ".repeat(entry.depth);
                let icon = match entry.kind {
                    NodeKind::Dir if entry.expanded => "▼ ",
                    NodeKind::Dir => "▶ ",
                    NodeKind::File => "  ",
                };

                let name_style = match entry.kind {
                    NodeKind::Dir => Style::default().fg(Color::Blue).add_modifier(Modifier::BOLD),
                    NodeKind::File => Style::default().fg(Color::White),
                };

                let line = Line::from(vec![
                    Span::raw(indent),
                    Span::styled(icon.to_string(), Style::default().fg(Color::DarkGray)),
                    Span::styled(entry.name.clone(), name_style),
                ]);

                let item = ListItem::new(line);
                if i == selected {
                    item.style(Style::default().bg(Color::DarkGray))
                } else {
                    item
                }
            })
            .collect();

        let visible_count = viewport_height.min(tree.flat.len().saturating_sub(scroll));
        let hits: Vec<(Rect, usize)> = (0..visible_count)
            .map(|row_idx| {
                let flat_idx = scroll + row_idx;
                let row_rect = Rect::new(inner.x, inner.y + row_idx as u16, inner.width, 1);
                (row_rect, flat_idx)
            })
            .collect();

        (items, hits)
    };

    // Register row-level hit targets (on top of pane)
    for (rect, flat_idx) in hit_entries {
        app.hit_map_mut().push(rect, HitTarget::TreeEntry(flat_idx));
    }

    let list = List::new(items);
    frame.render_widget(list, inner);
}

fn draw_git_placeholder(frame: &mut Frame, app: &mut App, area: Rect) {
    let focus_style = if matches!(app.focus(), Focus::Sidebar) {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(focus_style)
        .title(" Git ");

    let inner = block.inner(area);
    frame.render_widget(block, area);

    if inner.height < 4 {
        return;
    }

    // Commit input
    let input_area = Rect::new(inner.x, inner.y, inner.width, 1);
    let input_style = if app.git_panel.input_focused {
        Style::default().fg(Color::White).bg(Color::DarkGray)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    let input_text = if app.git_panel.commit_message.is_empty() && !app.git_panel.input_focused {
        "Press 'c' to type commit message...".to_string()
    } else {
        app.git_panel.commit_message.clone()
    };
    let input = Paragraph::new(input_text).style(input_style);
    frame.render_widget(input, input_area);
    app.hit_map_mut().push(input_area, HitTarget::CommitInput);

    // Commit button
    let btn_area = Rect::new(inner.x, inner.y + 1, inner.width.min(20), 1);
    let btn_style = if app.git_panel.commit_message.trim().is_empty() {
        Style::default().fg(Color::DarkGray)
    } else {
        Style::default().fg(Color::Black).bg(Color::Cyan)
    };
    let btn = Paragraph::new(" Commit ").style(btn_style);
    frame.render_widget(btn, btn_area);
    app.hit_map_mut().push(btn_area, HitTarget::CommitButton);

    // Git entries list
    let list_start_y = inner.y + 3;
    let list_height = inner.height.saturating_sub(3) as usize;

    let entries = app.git_entries();
    let selected = app.git_panel.selected;

    // Render section headers and entries
    let mut staged_entries: Vec<(usize, String, &str, bool)> = Vec::new();
    let mut unstaged_entries: Vec<(usize, String, &str, bool)> = Vec::new();

    for (i, entry) in entries.iter().enumerate() {
        let label = entry.status.label();
        if entry.is_staged {
            staged_entries.push((i, entry.path.clone(), label, i == selected));
        } else {
            unstaged_entries.push((i, entry.path.clone(), label, i == selected));
        }
    }

    let mut items: Vec<ListItem> = Vec::new();
    let mut hit_indices: Vec<Option<usize>> = Vec::new();

    // Staged section
    if !staged_entries.is_empty() {
        items.push(ListItem::new(Line::from(vec![
            Span::styled(
                format!("Staged ({})", staged_entries.len()),
                Style::default().fg(Color::DarkGray).add_modifier(Modifier::BOLD),
            ),
        ])));
        hit_indices.push(None);

        for (idx, path, label, is_sel) in &staged_entries {
            let filename = path.rsplit('/').next().unwrap_or(path);
            let dir = if path.contains('/') {
                &path[..path.len() - filename.len()]
            } else {
                ""
            };
            let line = Line::from(vec![
                Span::styled(format!(" {} ", label), Style::default().fg(Color::Green)),
                Span::raw(filename.to_string()),
                Span::styled(format!(" {}", dir), Style::default().fg(Color::DarkGray)),
            ]);
            let item = ListItem::new(line);
            items.push(if *is_sel {
                item.style(Style::default().bg(Color::DarkGray))
            } else {
                item
            });
            hit_indices.push(Some(*idx));
        }
    }

    // Unstaged section
    if !unstaged_entries.is_empty() {
        items.push(ListItem::new(Line::from(vec![
            Span::styled(
                format!("Changes ({})", unstaged_entries.len()),
                Style::default().fg(Color::DarkGray).add_modifier(Modifier::BOLD),
            ),
        ])));
        hit_indices.push(None);

        for (idx, path, label, is_sel) in &unstaged_entries {
            let filename = path.rsplit('/').next().unwrap_or(path);
            let dir = if path.contains('/') {
                &path[..path.len() - filename.len()]
            } else {
                ""
            };
            let status_color = match *label {
                "M" => Color::Yellow,
                "U" => Color::Green,
                "D" => Color::Red,
                _ => Color::White,
            };
            let line = Line::from(vec![
                Span::styled(format!(" {} ", label), Style::default().fg(status_color)),
                Span::raw(filename.to_string()),
                Span::styled(format!(" {}", dir), Style::default().fg(Color::DarkGray)),
            ]);
            let item = ListItem::new(line);
            items.push(if *is_sel {
                item.style(Style::default().bg(Color::DarkGray))
            } else {
                item
            });
            hit_indices.push(Some(*idx));
        }
    }

    // Register hit targets
    let list_area = Rect::new(inner.x, list_start_y, inner.width, list_height as u16);
    for (row, maybe_idx) in hit_indices.iter().enumerate().take(list_height) {
        if let Some(idx) = maybe_idx {
            let row_rect = Rect::new(list_area.x, list_area.y + row as u16, list_area.width, 1);
            app.hit_map_mut().push(row_rect, HitTarget::GitEntry(*idx));
        }
    }

    let list = List::new(items).highlight_style(Style::default());
    frame.render_widget(list, list_area);
}

fn draw_preview(frame: &mut Frame, app: &mut App, area: Rect) {
    let focus_style = if matches!(app.focus(), Focus::Preview) {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let title = match app.selection().ws_path() {
        Some(p) => format!(" {} ", p),
        None => " Preview ".to_string(),
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(focus_style)
        .title(title);

    let inner = block.inner(area);
    frame.render_widget(block, area);

    // Store actual viewport height and clamp preview scroll for resize safety
    let pv_height = inner.height as usize;
    app.preview_viewport_height = pv_height;
    app.preview_mut().clamp_scroll(pv_height);

    let preview = app.preview();

    // Branch on selection, not on lines content — empty file is a valid loaded state
    if app.selection().ws_path().is_none() {
        let msg = Paragraph::new("No file selected")
            .style(Style::default().fg(Color::DarkGray));
        frame.render_widget(msg, inner);
        return;
    }

    let viewport_height = inner.height as usize;
    let lines: Vec<Line> = preview
        .lines
        .iter()
        .enumerate()
        .skip(preview.scroll)
        .take(viewport_height)
        .map(|(i, line)| {
            let line_num = format!("{:>4} ", i + 1);
            let mut spans = vec![Span::styled(line_num, Style::default().fg(Color::DarkGray))];
            spans.extend(line.spans.iter().cloned());
            Line::from(spans)
        })
        .collect();

    let paragraph = Paragraph::new(lines);
    frame.render_widget(paragraph, inner);
}

fn draw_statusbar(frame: &mut Frame, app: &App, area: Rect) {
    let branch = match &app.snapshot {
        Some(snap) => snap.branch.as_str(),
        None => "no git",
    };

    let file_info = match app.selection().ws_path() {
        Some(p) => p.to_string(),
        None => String::new(),
    };

    let status = format!("  {} | {} | Ctrl+Q quit", branch, file_info);
    let paragraph = Paragraph::new(status)
        .style(Style::default().fg(Color::DarkGray).bg(Color::Black));
    frame.render_widget(paragraph, area);
}
