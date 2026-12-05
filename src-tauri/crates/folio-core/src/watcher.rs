use notify::{Config, Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::thread;
use std::time::{Duration, Instant};

/// Cross-platform filesystem watcher (FSEvents on macOS, ReadDirectoryChangesW on Windows, inotify on Linux)
/// powered by the `notify` crate. Debounces filesystem bursts before invoking `on_change`.
pub struct RootWatcher {
    _watcher: RecommendedWatcher,
}

impl RootWatcher {
    pub fn start<F>(paths: Vec<PathBuf>, on_change: F) -> notify::Result<Self>
    where
        F: Fn() + Send + 'static,
    {
        let (tx, rx) = channel::<notify::Result<Event>>();
        let mut watcher = RecommendedWatcher::new(
            move |res| {
                let _ = tx.send(res);
            },
            Config::default(),
        )?;

        for path in paths {
            if path.is_dir() {
                let _ = watcher.watch(&path, RecursiveMode::Recursive);
            }
        }

        thread::spawn(move || {
            let debounce = Duration::from_secs(2);
            let mut last_event: Option<Instant> = None;

            loop {
                match rx.recv_timeout(Duration::from_millis(400)) {
                    Ok(Ok(event)) => {
                        let relevant = event.paths.iter().any(|p| {
                            p.extension()
                                .and_then(|e| e.to_str())
                                .map(|ext| {
                                    matches!(
                                        ext.to_ascii_lowercase().as_str(),
                                        "jpg" | "jpeg" | "heic" | "heif" | "hif" | "png" | "mp4" | "mov" | "m4v" | "webp" | "tif" | "tiff"
                                    )
                                })
                                .unwrap_or(false)
                        });
                        if relevant {
                            last_event = Some(Instant::now());
                        }
                    }
                    Ok(Err(_)) => {}
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        if let Some(ts) = last_event {
                            if ts.elapsed() >= debounce {
                                last_event = None;
                                on_change();
                            }
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        Ok(Self { _watcher: watcher })
    }
}
