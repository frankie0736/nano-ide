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

fn draw_git_placeholder(frame: &mut Frame, app: &App, area: Rect) {
    let focus_style = if matches!(app.focus(), Focus::Sidebar) {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default().fg(Color::DarkGray)
    };

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(focus_style)
        .title(" Git (Phase 4) ");

    frame.render_widget(block, area);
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
    let branch = if app.workspace().is_git() { "main" } else { "no git" };

    let file_info = match app.selection().ws_path() {
        Some(p) => p.to_string(),
        None => String::new(),
    };

    let status = format!("  {} | {} | Ctrl+Q quit", branch, file_info);
    let paragraph = Paragraph::new(status)
        .style(Style::default().fg(Color::DarkGray).bg(Color::Black));
    frame.render_widget(paragraph, area);
}
