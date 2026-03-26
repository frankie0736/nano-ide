use ratatui::style::Color;

/// Catppuccin Mocha palette, extracted from mockup.html CSS variables.
pub struct Theme;

impl Theme {
    pub const BG: Color = Color::Rgb(30, 30, 46);        // #1e1e2e
    pub const SURFACE: Color = Color::Rgb(24, 24, 37);   // #181825
    pub const OVERLAY: Color = Color::Rgb(49, 50, 68);   // #313244
    pub const TEXT: Color = Color::Rgb(205, 214, 244);    // #cdd6f4
    pub const SUBTEXT: Color = Color::Rgb(108, 112, 134); // #6c7086
    pub const BLUE: Color = Color::Rgb(137, 180, 250);    // #89b4fa
    pub const GREEN: Color = Color::Rgb(166, 227, 161);   // #a6e3a1
    pub const YELLOW: Color = Color::Rgb(249, 226, 175);  // #f9e2af
    pub const RED: Color = Color::Rgb(243, 139, 168);     // #f38ba8
    pub const MAUVE: Color = Color::Rgb(203, 166, 247);   // #cba6f7
    pub const TEAL: Color = Color::Rgb(148, 226, 213);    // #94e2d5
    pub const PEACH: Color = Color::Rgb(250, 179, 135);   // #fab387
    pub const CYAN: Color = Color::Rgb(137, 220, 235);    // #89dceb
}
