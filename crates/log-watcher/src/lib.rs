//! Real-time watcher for Path of Exile 2 `Client.txt` trade whispers and game events.

use std::path::PathBuf;

use thiserror::Error;

/// Errors emitted while watching or reading `Client.txt`.
#[derive(Debug, Error)]
pub enum WatchError {
    #[error("failed to watch client log file: {0}")]
    Notify(#[from] notify::Error),
    #[error("I/O error reading client log: {0}")]
    Io(#[from] std::io::Error),
    #[error("Client.txt not found at {0}")]
    NotFound(PathBuf),
}

/// Configuration for the `Client.txt` log watcher.
#[derive(Debug, Clone)]
pub struct LogWatcherConfig {
    pub path: PathBuf,
}
