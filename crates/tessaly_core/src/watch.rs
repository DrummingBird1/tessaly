//! Watching files for changes, for hot-reload during development.
//!
//! Available with the `hot-reload` feature. Shipped games normally leave it
//! off.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use notify::{EventKind, RecursiveMode, Watcher};

/// A file watch could not be set up.
#[derive(Debug)]
pub struct WatchError(notify::Error);

impl fmt::Display for WatchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot watch files: {}", self.0)
    }
}

impl std::error::Error for WatchError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        Some(&self.0)
    }
}

/// Reports files that were created or written under watched paths.
///
/// Editors often save a file in several steps (truncate, write, rename), so
/// a path is reported only once it has been quiet for the debounce time,
/// and only once per burst of changes. Poll [`changed`](Self::changed) once
/// per frame.
pub struct FileWatcher {
    watcher: notify::RecommendedWatcher,
    events: Receiver<notify::Result<notify::Event>>,
    /// Changed paths and when they last changed.
    pending: BTreeMap<PathBuf, Instant>,
    debounce: Duration,
}

impl fmt::Debug for FileWatcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("FileWatcher")
            .field("pending", &self.pending.len())
            .field("debounce", &self.debounce)
            .finish_non_exhaustive()
    }
}

impl FileWatcher {
    /// The default quiet time before a change is reported.
    pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(100);

    /// A watcher that watches nothing yet.
    pub fn new() -> Result<Self, WatchError> {
        let (sender, events) = channel();
        let watcher = notify::recommended_watcher(move |event| {
            // The receiver is gone only when the watcher is dropped.
            let _ = sender.send(event);
        })
        .map_err(WatchError)?;
        Ok(Self {
            watcher,
            events,
            pending: BTreeMap::new(),
            debounce: Self::DEFAULT_DEBOUNCE,
        })
    }

    /// Sets the quiet time before a change is reported.
    #[must_use]
    pub fn with_debounce(mut self, debounce: Duration) -> Self {
        self.debounce = debounce;
        self
    }

    /// Watches a file, or a directory and everything below it.
    pub fn watch(&mut self, path: &Path) -> Result<(), WatchError> {
        self.watcher
            .watch(path, RecursiveMode::Recursive)
            .map_err(WatchError)
    }

    /// Stops watching a path given to [`watch`](Self::watch).
    pub fn unwatch(&mut self, path: &Path) -> Result<(), WatchError> {
        self.watcher.unwatch(path).map_err(WatchError)
    }

    /// The files that were created or written and have been quiet since,
    /// sorted. Each burst of changes to a file is reported once.
    pub fn changed(&mut self) -> Vec<PathBuf> {
        self.changed_at(Instant::now())
    }

    fn changed_at(&mut self, now: Instant) -> Vec<PathBuf> {
        while let Ok(event) = self.events.try_recv() {
            let event = match event {
                Ok(event) => event,
                Err(e) => {
                    log::warn!("file watcher: {e}");
                    continue;
                }
            };
            if matches!(event.kind, EventKind::Create(_) | EventKind::Modify(_)) {
                for path in event.paths {
                    self.pending.insert(path, now);
                }
            }
        }
        let ready: Vec<PathBuf> = self
            .pending
            .iter()
            .filter(|&(_, &at)| now.duration_since(at) >= self.debounce)
            .map(|(path, _)| path.clone())
            .collect();
        for path in &ready {
            self.pending.remove(path);
        }
        // Directories change when their files do; only files are reported.
        ready.into_iter().filter(|path| path.is_file()).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::thread::sleep;

    use super::*;

    fn wait_for(watcher: &mut FileWatcher, path: &Path) -> Vec<PathBuf> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let changed = watcher.changed();
            if changed
                .iter()
                .any(|p| p.ends_with(path.file_name().unwrap()))
            {
                return changed;
            }
            assert!(
                Instant::now() < deadline,
                "no change reported for {}",
                path.display()
            );
            sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn reports_written_and_created_files_once() {
        let dir = std::env::temp_dir().join(format!("tessaly-watch-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("sub")).unwrap();
        let existing = dir.join("a.txt");
        fs::write(&existing, "one").unwrap();

        let mut watcher = FileWatcher::new()
            .unwrap()
            .with_debounce(Duration::from_millis(50));
        watcher.watch(&dir).unwrap();
        // Some backends report the setup itself; start from a quiet state.
        sleep(Duration::from_millis(200));
        let _ = watcher.changed();

        // Several writes in a burst are one change.
        for text in ["two", "three", "four"] {
            fs::write(&existing, text).unwrap();
        }
        let changed = wait_for(&mut watcher, &existing);
        assert_eq!(changed.len(), 1, "{changed:?}");
        sleep(Duration::from_millis(100));
        assert!(watcher.changed().is_empty());

        // New files below the directory are seen too.
        let created = dir.join("sub").join("b.txt");
        fs::write(&created, "new").unwrap();
        wait_for(&mut watcher, &created);

        drop(watcher);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn waits_for_the_debounce_time() {
        let mut watcher = FileWatcher::new().unwrap();
        let start = Instant::now();
        let file = std::env::current_exe().unwrap();
        watcher.pending.insert(file.clone(), start);
        assert!(
            watcher
                .changed_at(start + Duration::from_millis(50))
                .is_empty()
        );
        assert_eq!(
            watcher.changed_at(start + FileWatcher::DEFAULT_DEBOUNCE),
            [file]
        );
    }
}
