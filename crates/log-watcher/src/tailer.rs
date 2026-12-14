//! Streaming offset-based tailer and file watcher for Path of Exile 2 `Client.txt`.

use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use notify::{Event, RecursiveMode, Watcher};
use tracing::{debug, warn};

use crate::WatchError;
use crate::parser::{LogEvent, parse_log_line};

/// Incremental tailer that reads only newly appended lines from `Client.txt` using byte offsets.
#[derive(Debug)]
pub struct LogTailer {
    path: PathBuf,
    offset: u64,
    partial: Vec<u8>,
}

impl LogTailer {
    /// Creates a new tailer for `path`. When `seek_to_end` is `true`, skips all existing file contents.
    pub fn new(path: PathBuf, seek_to_end: bool) -> Result<Self, WatchError> {
        if !path.is_file() {
            return Err(WatchError::NotFound(path));
        }

        let offset = if seek_to_end {
            fs::metadata(&path)?.len()
        } else {
            0
        };

        Ok(Self {
            path,
            offset,
            partial: Vec::new(),
        })
    }

    /// Returns the watched file path.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns the current committed byte offset.
    #[must_use]
    pub const fn offset(&self) -> u64 {
        self.offset
    }

    /// Reads newly appended bytes since the last poll and parses complete lines into [`LogEvent`]s.
    pub fn poll_new_events(&mut self) -> Result<Vec<LogEvent>, WatchError> {
        let mut file = match File::open(&self.path) {
            Ok(f) => f,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(err) => return Err(err.into()),
        };

        let len = file.metadata()?.len();
        if len < self.offset {
            // File was truncated or recreated on game restart.
            debug!(
                old_offset = self.offset,
                new_len = len,
                "Client.txt rotated/truncated; resetting offset"
            );
            self.offset = 0;
            self.partial.clear();
        }

        if len == self.offset {
            return Ok(Vec::new());
        }

        file.seek(SeekFrom::Start(self.offset))?;
        let to_read = (len - self.offset) as usize;
        let mut chunk = vec![0u8; to_read];
        file.read_exact(&mut chunk)?;
        self.offset += chunk.len() as u64;

        self.partial.extend_from_slice(&chunk);
        let mut events = Vec::new();

        while let Some(nl_pos) = self.partial.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = self.partial.drain(..=nl_pos).collect();
            let line = String::from_utf8_lossy(&line_bytes);
            if let Some(ev) = parse_log_line(&line) {
                events.push(ev);
            }
        }

        Ok(events)
    }
}

/// Active background `Client.txt` watcher handle; stops the watcher thread cleanly on `Drop`.
#[derive(Debug)]
pub struct LogWatcherHandle {
    path: PathBuf,
    stop_flag: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl LogWatcherHandle {
    /// Returns the `Client.txt` path being monitored by this watcher.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for LogWatcherHandle {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

/// Spawns a background filesystem + fallback-flush watcher on `path` that emits new [`LogEvent`]s.
pub fn spawn_watcher<F>(path: PathBuf, mut on_event: F) -> Result<LogWatcherHandle, WatchError>
where
    F: FnMut(LogEvent) + Send + 'static,
{
    let mut tailer = LogTailer::new(path.clone(), true)?;
    let stop_flag = Arc::new(AtomicBool::new(false));
    let thread_stop = Arc::clone(&stop_flag);

    let (fs_tx, fs_rx) = mpsc::channel::<()>();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<Event>| {
        if res.is_ok() {
            let _ = fs_tx.send(());
        }
    })?;

    let watch_target = path.parent().unwrap_or_else(|| Path::new("."));
    watcher.watch(watch_target, RecursiveMode::NonRecursive)?;

    let watched_path = path.clone();
    let thread = thread::Builder::new()
        .name("poqol-log-watcher".to_owned())
        .spawn(move || {
            let _keep_watcher_alive = watcher;
            debug!(path = %watched_path.display(), "Started Client.txt tail watcher");

            while !thread_stop.load(Ordering::SeqCst) {
                // Wake on notify event or fallback NTFS 500ms tick (Win32 buffered appends may delay ReadDirectoryChangesW).
                let _ = fs_rx.recv_timeout(Duration::from_millis(500));
                if thread_stop.load(Ordering::SeqCst) {
                    break;
                }
                while fs_rx.try_recv().is_ok() {}

                match tailer.poll_new_events() {
                    Ok(events) => {
                        for ev in events {
                            on_event(ev);
                        }
                    }
                    Err(err) => {
                        warn!(error = %err, "Failed polling Client.txt delta");
                    }
                }
            }

            debug!(path = %watched_path.display(), "Stopped Client.txt tail watcher");
        })?;

    Ok(LogWatcherHandle {
        path,
        stop_flag,
        thread: Some(thread),
    })
}

/// Attempts to locate PoE 2's `Client.txt` across standard Standalone and Steam library folders.
#[must_use]
pub fn detect_client_log_path() -> Option<PathBuf> {
    let mut candidates = Vec::new();

    for drive in ["C:", "D:", "E:", "F:"] {
        candidates.push(PathBuf::from(format!(
            r"{drive}\Program Files (x86)\Grinding Gear Games\Path of Exile 2\logs\Client.txt"
        )));
        candidates.push(PathBuf::from(format!(
            r"{drive}\Games\Path of Exile 2\logs\Client.txt"
        )));
        candidates.push(PathBuf::from(format!(
            r"{drive}\Path of Exile 2\logs\Client.txt"
        )));
        candidates.push(PathBuf::from(format!(
            r"{drive}\Program Files (x86)\Steam\steamapps\common\Path of Exile 2\logs\Client.txt"
        )));
        candidates.push(PathBuf::from(format!(
            r"{drive}\SteamLibrary\steamapps\common\Path of Exile 2\logs\Client.txt"
        )));
    }

    // Check Steam libraryfolders.vdf if installed
    let vdf_paths = [
        r"C:\Program Files (x86)\Steam\steamapps\libraryfolders.vdf",
        r"C:\Program Files\Steam\steamapps\libraryfolders.vdf",
        r"D:\Steam\steamapps\libraryfolders.vdf",
    ];
    for vdf in vdf_paths {
        if let Ok(content) = fs::read_to_string(vdf) {
            for lib_root in parse_steam_library_paths(&content) {
                candidates.push(
                    lib_root
                        .join("steamapps")
                        .join("common")
                        .join("Path of Exile 2")
                        .join("logs")
                        .join("Client.txt"),
                );
            }
        }
    }

    candidates.into_iter().find(|p| p.is_file())
}

fn parse_steam_library_paths(vdf: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for line in vdf.lines() {
        let trimmed = line.trim();
        if let Some(after_key) = trimmed.strip_prefix("\"path\"")
            && let Some((_, rest)) = after_key.split_once('"')
            && let Some((raw_path, _)) = rest.split_once('"')
        {
            let normalized = raw_path.replace("\\\\", "\\");
            if !normalized.is_empty() {
                out.push(PathBuf::from(normalized));
            }
        }
    }
    out
}
