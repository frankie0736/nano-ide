mod app;
mod editor;
mod event;
mod files;
mod git;
mod highlight;
mod model;
mod theme;
mod ui;

use std::env;
use std::io;
use std::time::Duration;

use crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{backend::CrosstermBackend, Terminal};

use app::{Action, App};
use event::{AppEvent, EventHandler};
use model::workspace::Workspace;

/// RAII guard: restores terminal on drop (normal exit, error, or panic).
/// Created before any terminal mutation so cleanup always runs.
struct TerminalGuard {
    active: bool,
}

impl TerminalGuard {
    /// Must be called BEFORE any terminal mutation.
    fn new() -> Self {
        Self { active: false }
    }

    /// Perform terminal setup. On failure, Drop still runs to clean up
    /// any partial state (e.g. raw mode enabled but alt screen failed).
    fn init(&mut self) -> anyhow::Result<Terminal<CrosstermBackend<io::Stdout>>> {
        // Install panic hook first
        let original_hook = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let _ = disable_raw_mode();
            let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
            original_hook(info);
        }));

        enable_raw_mode()?;
        self.active = true; // from here, Drop will clean up

        let mut stdout = io::stdout();
        execute!(stdout, EnterAlternateScreen, EnableMouseCapture)?;
        let backend = CrosstermBackend::new(stdout);
        let terminal = Terminal::new(backend)?;

        Ok(terminal)
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        if self.active {
            let _ = disable_raw_mode();
            let _ = execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture);
        }
    }
}

fn main() -> anyhow::Result<()> {
    let root = match env::args().nth(1) {
        Some(p) => {
            let p = std::path::PathBuf::from(p);
            // Canonicalize to resolve symlinks and validate existence
            p.canonicalize()?
        }
        None => env::current_dir()?,
    };

    let workspace = Workspace::discover(root)?;
    let file_tree = files::build_file_tree(workspace.root())?;
    let highlight = crate::highlight::HighlightAssets::new();

    let mut guard = TerminalGuard::new();
    let mut terminal = guard.init()?;

    run(&mut terminal, workspace, file_tree, highlight)
}

fn run(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    workspace: Workspace,
    file_tree: crate::model::file_tree::FileTree,
    highlight: crate::highlight::HighlightAssets,
) -> anyhow::Result<()> {
    let mut app = App::new(workspace, file_tree, highlight);
    let events = EventHandler::new(Duration::from_millis(250));

    loop {
        terminal.draw(|frame| ui::draw(frame, &mut app))?;

        match events.next()? {
            AppEvent::Key(key) => match app.handle_key(key) {
                Action::Quit => return Ok(()),
                Action::OpenEditor(path) => {
                    // Pause event thread — only proceed if ack received
                    if let Err(e) = events.pause() {
                        eprintln!("cannot open editor: {}", e);
                    } else {
                        disable_raw_mode()?;
                        execute!(io::stdout(), LeaveAlternateScreen, DisableMouseCapture)?;

                        if let Err(e) = editor::open_editor(&path) {
                            eprintln!("editor error: {}", e);
                        }

                        enable_raw_mode()?;
                        execute!(io::stdout(), EnterAlternateScreen, EnableMouseCapture)?;
                        *terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;

                        events.resume();
                        app.on_editor_return();
                    }
                }
                Action::None => {}
            },
            AppEvent::Mouse(mouse) => match app.handle_mouse(mouse) {
                Action::Quit => return Ok(()),
                Action::OpenEditor(_) => {} // mouse doesn't trigger editor
                Action::None => {}
            },
            AppEvent::Resize => {}
            AppEvent::Tick => {
                app.tick();
            }
        }
    }
}
