use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

/// Debounced filesystem watcher for `config.toml`, `groups.toml`, `monitors.toml`, and `themes/*.toml`.
pub struct ConfigWatcher {
    _watcher: RecommendedWatcher,
    rx: Receiver<bool>,
}

impl ConfigWatcher {
    pub fn start(paths: Vec<PathBuf>, debounce: Duration) -> notify::Result<Self> {
        Self::start_filtered(paths, debounce, RecursiveMode::Recursive, true)
    }

    /// Watch a directory (e.g. `~/Desktop`) non-recursively for any file create/modify/remove.
    pub fn start_directory(dir: PathBuf, debounce: Duration) -> notify::Result<Self> {
        Self::start_filtered(vec![dir], debounce, RecursiveMode::NonRecursive, false)
    }

    fn start_filtered(
        paths: Vec<PathBuf>,
        debounce: Duration,
        mode: RecursiveMode,
        toml_only: bool,
    ) -> notify::Result<Self> {
        let (raw_tx, raw_rx) = mpsc::channel::<()>();
        let (out_tx, out_rx) = mpsc::channel::<bool>();

        let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
            if let Ok(event) = res {
                let is_relevant = matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                ) && (!toml_only
                    || event.paths.iter().any(|p| {
                        p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("toml"))
                    }));
                if is_relevant {
                    let _ = raw_tx.send(());
                }
            }
        })?;

        for path in paths {
            if toml_only {
                let _ = std::fs::create_dir_all(&path);
            }
            if path.exists() {
                watcher.watch(&path, mode)?;
            }
        }

        let last_event = Arc::new(Mutex::new(None::<Instant>));
        let last_clone = Arc::clone(&last_event);
        thread::spawn(move || {
            loop {
                match raw_rx.recv_timeout(Duration::from_millis(25)) {
                    Ok(()) => {
                        if let Ok(mut guard) = last_clone.lock() {
                            *guard = Some(Instant::now());
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        let should_emit = if let Ok(mut guard) = last_clone.lock() {
                            match *guard {
                                Some(ts) if ts.elapsed() >= debounce => {
                                    *guard = None;
                                    true
                                }
                                _ => false,
                            }
                        } else {
                            false
                        };
                        if should_emit && out_tx.send(true).is_err() {
                            break;
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        Ok(Self {
            _watcher: watcher,
            rx: out_rx,
        })
    }

    /// Block until the next debounced filesystem change event, returning `None` only when closed.
    pub fn recv(&self) -> Option<bool> {
        self.rx.recv().ok()
    }

    pub fn recv_timeout(&self, timeout: Duration) -> Option<bool> {
        self.rx.recv_timeout(timeout).ok()
    }

    pub fn try_recv(&self) -> Option<bool> {
        self.rx.try_recv().ok()
    }
}
