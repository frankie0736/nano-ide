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
/// Supports ack-based pausing during external editor sessions.
pub struct EventHandler {
    rx: mpsc::Receiver<AppEvent>,
    pause_flag: Arc<AtomicBool>,
    /// Worker sends ack when it has confirmed it's paused (not in poll/read).
    pause_ack_rx: mpsc::Receiver<()>,
}

impl EventHandler {
    pub fn new(tick_rate: Duration) -> Self {
        let (tx, rx) = mpsc::channel();
        let pause_flag = Arc::new(AtomicBool::new(false));
        let (ack_tx, ack_rx) = mpsc::channel::<()>();
        let flag_clone = pause_flag.clone();

        thread::spawn(move || {
            let run = || -> anyhow::Result<()> {
                loop {
                    // Check pause flag BEFORE entering poll
                    if flag_clone.load(Ordering::Acquire) {
                        // Signal to main thread: "I am paused, not in poll/read"
                        let _ = ack_tx.send(());
                        // Spin-wait until unpaused
                        while flag_clone.load(Ordering::Acquire) {
                            thread::sleep(Duration::from_millis(20));
                        }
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

        Self { rx, pause_flag, pause_ack_rx: ack_rx }
    }

    pub fn next(&self) -> anyhow::Result<AppEvent> {
        Ok(self.rx.recv()?)
    }

    /// Pause event polling and WAIT for the worker to confirm it's not in poll/read.
    /// Returns error if ack not received — editor must not be launched in that case.
    /// On failure, rolls back the pause flag so the event thread continues normally.
    pub fn pause(&self) -> anyhow::Result<()> {
        self.pause_flag.store(true, Ordering::Release);
        match self.pause_ack_rx.recv_timeout(Duration::from_secs(2)) {
            Ok(()) => Ok(()),
            Err(_) => {
                // Rollback: restore event thread to running state
                self.pause_flag.store(false, Ordering::Release);
                anyhow::bail!("event thread did not acknowledge pause")
            }
        }
    }

    /// Resume event polling. Drains any stale events from the channel.
    pub fn resume(&self) {
        while self.rx.try_recv().is_ok() {}
        self.pause_flag.store(false, Ordering::Release);
    }
}
