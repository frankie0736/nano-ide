use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use syntect::easy::HighlightLines;
use syntect::highlighting::Style as SynStyle;
use syntect::highlighting::{Theme, ThemeSet};
use syntect::parsing::SyntaxSet;

/// Loaded once at startup, reused for all highlighting.
pub struct HighlightAssets {
    pub syntax_set: SyntaxSet,
    pub theme: Theme,
}

impl HighlightAssets {
    pub fn new() -> Self {
        let syntax_set = SyntaxSet::load_defaults_newlines();
        let theme_set = ThemeSet::load_defaults();
        let theme = theme_set.themes["base16-ocean.dark"].clone();
        Self { syntax_set, theme }
    }

    /// Highlight only the visible viewport lines from raw content.
    /// For performance, only processes lines from `skip` onward (resets highlighter state).
    /// Trades cross-line highlighting accuracy for speed on large files.
    pub fn highlight_viewport(
        &self,
        content: &str,
        filename: &str,
        skip: usize,
        take: usize,
    ) -> Vec<Line<'static>> {
        let ext = filename.rsplit('.').next().unwrap_or("");
        let syntax = self
            .syntax_set
            .find_syntax_by_extension(ext)
            .unwrap_or_else(|| self.syntax_set.find_syntax_plain_text());

        let mut highlighter = HighlightLines::new(syntax, &self.theme);

        content
            .lines()
            .skip(skip)
            .take(take)
            .map(|line| {
                let line_with_nl = format!("{}\n", line);
                let ranges = highlighter
                    .highlight_line(&line_with_nl, &self.syntax_set)
                    .unwrap_or_default();
                let spans: Vec<Span<'static>> = ranges
                    .into_iter()
                    .map(|(style, text)| {
                        Span::styled(
                            text.trim_end_matches('\n').to_string(),
                            syn_style_to_ratatui(style),
                        )
                    })
                    .collect();
                Line::from(spans)
            })
            .collect()
    }
}

fn syn_style_to_ratatui(style: SynStyle) -> Style {
    let fg = Color::Rgb(style.foreground.r, style.foreground.g, style.foreground.b);
    Style::default().fg(fg)
}
