use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crossterm::event::{self, Event as CtEvent, KeyEvent, MouseEvent};

pub enum AppEvent {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Resize(u16, u16),
    Tick,
}

/// Spawns a background thread that polls crossterm events and sends AppEvent.
/// Supports pausing during external editor sessions.
pub struct EventHandler {
    rx: mpsc::Receiver<AppEvent>,
    paused: Arc<AtomicBool>,
}

impl EventHandler {
    pub fn new(tick_rate: Duration) -> Self {
        let (tx, rx) = mpsc::channel();
        let paused = Arc::new(AtomicBool::new(false));
        let paused_clone = paused.clone();

        thread::spawn(move || {
            let run = || -> anyhow::Result<()> {
                loop {
                    // When paused, spin-wait without polling stdin
                    if paused_clone.load(Ordering::Relaxed) {
                        thread::sleep(Duration::from_millis(50));
                        continue;
                    }

                    if event::poll(tick_rate)? {
                        let ev = event::read()?;
                        let app_event = match ev {
                            CtEvent::Key(k) => AppEvent::Key(k),
                            CtEvent::Mouse(m) => AppEvent::Mouse(m),
                            CtEvent::Resize(w, h) => AppEvent::Resize(w, h),
                            _ => continue,
                        };
                        if tx.send(app_event).is_err() {
                            break;
                        }
                    } else {
                        if tx.send(AppEvent::Tick).is_err() {
                            break;
                        }
                    }
                }
                Ok(())
            };
            let _ = run();
        });

        Self { rx, paused }
    }

    pub fn next(&self) -> anyhow::Result<AppEvent> {
        Ok(self.rx.recv()?)
    }

    /// Pause event polling (for external editor sessions).
    pub fn pause(&self) {
        self.paused.store(true, Ordering::Relaxed);
    }

    /// Resume event polling. Drains any stale events from the channel.
    pub fn resume(&self) {
        // Drain stale events
        while self.rx.try_recv().is_ok() {}
        self.paused.store(false, Ordering::Relaxed);
    }
}
