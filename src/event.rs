use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use crossterm::event::{self, Event as CtEvent, KeyEvent, MouseEvent};

pub enum AppEvent {
    Key(KeyEvent),
    Mouse(MouseEvent),
    Resize,
    Tick,
}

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
                            CtEvent::Resize(_, _) => AppEvent::Resize,
                            _ => continue,
                        };
                        if tx.send(app_event).is_err() {
                            break;
                        }
                    } else if tx.send(AppEvent::Tick).is_err() {
                        break;
                    }
                }
                Ok(())
            };
            let _ = run();
        });

        Self { rx }
    }

    pub fn next(&self) -> anyhow::Result<AppEvent> {
        Ok(self.rx.recv()?)
    }
}
