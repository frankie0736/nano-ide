use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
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

pub struct EventHandler {
    rx: mpsc::Receiver<AppEvent>,
    pause_flag: Arc<AtomicBool>,
    generation: Arc<AtomicU64>,
    ack_rx: mpsc::Receiver<u64>,
}

impl EventHandler {
    pub fn new(tick_rate: Duration) -> Self {
        let (tx, rx) = mpsc::channel();
        let pause_flag = Arc::new(AtomicBool::new(false));
        let generation = Arc::new(AtomicU64::new(0));
        let (ack_tx, ack_rx) = mpsc::channel::<u64>();
        let flag_clone = pause_flag.clone();
        let gen_clone = generation.clone();

        thread::spawn(move || {
            let run = || -> anyhow::Result<()> {
                loop {
                    if flag_clone.load(Ordering::Acquire) {
                        // Send ack with current generation
                        let gen = gen_clone.load(Ordering::Acquire);
                        let _ = ack_tx.send(gen);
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

        Self { rx, pause_flag, generation, ack_rx }
    }

    pub fn next(&self) -> anyhow::Result<AppEvent> {
        Ok(self.rx.recv()?)
    }

    /// Pause event polling. Waits for worker to confirm with matching generation.
    /// On failure, rolls back flag.
    pub fn pause(&self) -> anyhow::Result<()> {
        let gen = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.pause_flag.store(true, Ordering::Release);

        // Wait for ack with matching generation
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                self.pause_flag.store(false, Ordering::Release);
                anyhow::bail!("event thread did not acknowledge pause");
            }
            match self.ack_rx.recv_timeout(remaining) {
                Ok(ack_gen) if ack_gen == gen => return Ok(()),
                Ok(_) => continue, // stale ack from previous generation, ignore
                Err(_) => {
                    self.pause_flag.store(false, Ordering::Release);
                    anyhow::bail!("event thread did not acknowledge pause");
                }
            }
        }
    }

    /// Resume event polling. Drains stale events.
    pub fn resume(&self) {
        while self.rx.try_recv().is_ok() {}
        self.pause_flag.store(false, Ordering::Release);
    }
}
