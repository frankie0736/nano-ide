use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crossterm::event::{self, Event as CtEvent, KeyEvent, MouseEvent};

/// Application-level events, decoupled from crossterm.
pub enum AppEvent {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Resize(u16, u16),
    Tick,
}

/// Spawns a background thread that polls crossterm events and sends AppEvent.
/// Terminal input errors are propagated — the main loop will exit with error
/// rather than silently going deaf.
pub struct EventHandler {
    rx: mpsc::Receiver<AppEvent>,
}

impl EventHandler {
    pub fn new(tick_rate: Duration) -> Self {
        let (tx, rx) = mpsc::channel();

        thread::spawn(move || {
            let run = || -> anyhow::Result<()> {
                loop {
                    if event::poll(tick_rate)? {
                        let ev = event::read()?;
                        let app_event = match ev {
                            CtEvent::Key(k) => AppEvent::Key(k),
                            CtEvent::Mouse(m) => AppEvent::Mouse(m),
                            CtEvent::Resize(w, h) => AppEvent::Resize(w, h),
                            _ => continue,
                        };
                        if tx.send(app_event).is_err() {
                            break; // main thread dropped receiver
                        }
                    } else {
                        if tx.send(AppEvent::Tick).is_err() {
                            break;
                        }
                    }
                }
                Ok(())
            };
            // If poll/read fails, drop tx so recv() returns RecvError → main loop exits
            let _ = run();
        });

        Self { rx }
    }

    pub fn next(&self) -> anyhow::Result<AppEvent> {
        Ok(self.rx.recv()?)
    }
}
