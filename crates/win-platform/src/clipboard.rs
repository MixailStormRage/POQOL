//! Safe clipboard item-capture cycle for Path of Exile 2:
//! 1. Snapshot user's existing clipboard text.
//! 2. Clear clipboard so stale item text cannot be re-read.
//! 3. Emulate `Ctrl+Alt+C` (advanced mod descriptions) and poll via `arboard` with timeout.
//! 4. Automatically fall back to `Ctrl+C` if `Ctrl+Alt+C` yields no item text.
//! 5. Restore user's original clipboard text unconditionally via an RAII guard.

use std::thread;
use std::time::{Duration, Instant};

use arboard::Clipboard;
use tracing::{debug, warn};

use crate::PlatformError;
use crate::game_window::{find_game_window, focus_game_window};
use crate::input::{
    send_chat_paste_and_enter, send_copy_item_shortcut, send_search_paste_shortcut,
};

const POE_ITEM_HEADERS: &[&str] = &["Item Class: ", "Rarity: ", "Класс предмета: ", "Редкость: "];

/// Timing and safety options for capturing hovered PoE 2 items from the clipboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClipboardCaptureConfig {
    /// Initial wait after sending the key chord before polling clipboard (ms).
    pub initial_delay_ms: u64,
    /// Interval between consecutive clipboard polls (ms).
    pub poll_interval_ms: u64,
    /// Timeout for a single copy attempt (`Ctrl+Alt+C` or fallback `Ctrl+C`) (ms).
    pub attempt_timeout_ms: u64,
    /// Whether to try `Ctrl+Alt+C` first before falling back to `Ctrl+C`.
    pub prefer_advanced_copy: bool,
    /// Whether to restore the user's previous clipboard contents after capturing.
    pub restore_clipboard: bool,
}

impl Default for ClipboardCaptureConfig {
    fn default() -> Self {
        Self {
            initial_delay_ms: 45,
            poll_interval_ms: 30,
            attempt_timeout_ms: 320,
            prefer_advanced_copy: true,
            restore_clipboard: true,
        }
    }
}

/// Successful result of capturing item text from the clipboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClipboardCaptureOutcome {
    /// Raw text copied by Path of Exile 2.
    pub text: String,
    /// True if `Ctrl+Alt+C` succeeded, false if fallback `Ctrl+C` was used.
    pub used_advanced_copy: bool,
    /// Total elapsed capture time in milliseconds.
    pub elapsed_ms: u64,
}

/// Returns true if `text` starts with a recognized EN or RU Path of Exile 2 item header.
#[must_use]
pub fn is_poe_item_text(text: &str) -> bool {
    let cleaned = text.trim_start_matches(['\u{feff}', '\u{200b}', ' ', '\t', '\r', '\n']);
    POE_ITEM_HEADERS
        .iter()
        .any(|prefix| cleaned.starts_with(prefix))
}

/// Writes plain UTF-8 text to the system clipboard.
pub fn write_clipboard_text(text: &str) -> Result<(), PlatformError> {
    let mut clipboard = Clipboard::new()
        .map_err(|err| PlatformError::Clipboard(format!("failed to open clipboard: {err}")))?;
    clipboard
        .set_text(text.to_owned())
        .map_err(|err| PlatformError::Clipboard(format!("failed to write clipboard text: {err}")))
}

/// Copies `text` to clipboard, focuses Path of Exile 2 (if running), and sends `Ctrl+F` -> `Ctrl+V`.
///
/// Returns `Ok(true)` if pasted into a running PoE 2 window, or `Ok(false)` if PoE 2 was not
/// detected (in which case `text` remains on the clipboard for manual pasting).
pub fn paste_search_text_to_game(text: &str) -> Result<bool, PlatformError> {
    write_clipboard_text(text)?;
    let Some(game) = find_game_window() else {
        return Ok(false);
    };
    focus_game_window(game.hwnd)?;
    thread::sleep(Duration::from_millis(45));
    send_search_paste_shortcut()?;
    Ok(true)
}

/// Sends a single chat command or reply (`Enter -> Ctrl+V -> Enter`) into Path of Exile 2,
/// preserving the user's clipboard contents when PoE 2 is running.
///
/// If PoE 2 is not running, writes `command` to the clipboard for manual pasting and returns `Ok(false)`.
pub fn send_chat_command_to_game(command: &str) -> Result<bool, PlatformError> {
    let Some(game) = find_game_window() else {
        write_clipboard_text(command)?;
        return Ok(false);
    };

    let mut clipboard = Clipboard::new()
        .map_err(|err| PlatformError::Clipboard(format!("failed to open clipboard: {err}")))?;
    let saved_text = clipboard.get_text().ok();
    let guard = ClipboardRestoreGuard {
        clipboard: &mut clipboard,
        saved_text,
        restore: true,
    };

    guard
        .clipboard
        .set_text(command.to_owned())
        .map_err(|err| PlatformError::Clipboard(format!("failed to write chat command: {err}")))?;

    focus_game_window(game.hwnd)?;
    thread::sleep(Duration::from_millis(45));
    send_chat_paste_and_enter()?;
    thread::sleep(Duration::from_millis(40));
    drop(guard);
    Ok(true)
}

/// Reads the current plain-text contents of the system clipboard without modifying it.
pub fn read_clipboard_text() -> Result<String, PlatformError> {
    let mut clipboard = Clipboard::new()
        .map_err(|err| PlatformError::Clipboard(format!("failed to open clipboard: {err}")))?;
    clipboard
        .get_text()
        .map_err(|err| PlatformError::Clipboard(format!("failed to read clipboard text: {err}")))
}

/// RAII guard that guarantees the user's previous clipboard text is restored on exit.
struct ClipboardRestoreGuard<'a> {
    clipboard: &'a mut Clipboard,
    saved_text: Option<String>,
    restore: bool,
}

impl Drop for ClipboardRestoreGuard<'_> {
    fn drop(&mut self) {
        if !self.restore {
            return;
        }
        if let Some(ref original) = self.saved_text {
            if let Err(err) = self.clipboard.set_text(original.clone()) {
                warn!(error = %err, "failed to restore previous clipboard text");
            }
        } else if let Err(err) = self.clipboard.clear() {
            warn!(error = %err, "failed to clear temporary item text from clipboard");
        }
    }
}

/// Captures the hovered item from Path of Exile 2 using the save -> `Ctrl+Alt+C` / `Ctrl+C` ->
/// poll -> restore cycle.
///
/// This function blocks the calling thread during polling and should be invoked from a worker
/// thread (e.g. `tokio::task::spawn_blocking`), never directly on the Slint UI thread.
pub fn capture_item_text(
    config: &ClipboardCaptureConfig,
) -> Result<ClipboardCaptureOutcome, PlatformError> {
    let started = Instant::now();
    let mut clipboard = Clipboard::new()
        .map_err(|err| PlatformError::Clipboard(format!("failed to open clipboard: {err}")))?;

    // Preserve user clipboard text only if it is not already stale PoE item text.
    let saved_text = match clipboard.get_text() {
        Ok(existing) if !existing.is_empty() && !is_poe_item_text(&existing) => Some(existing),
        _ => None,
    };

    let guard = ClipboardRestoreGuard {
        clipboard: &mut clipboard,
        saved_text,
        restore: config.restore_clipboard,
    };

    let attempts: &[bool] = if config.prefer_advanced_copy {
        &[true, false]
    } else {
        &[false]
    };

    for &advanced in attempts {
        if let Err(err) = guard.clipboard.clear() {
            warn!(error = %err, "failed to clear clipboard before copy attempt");
        }

        send_copy_item_shortcut(advanced)?;

        if let Some(text) = poll_for_item_text(
            guard.clipboard,
            Duration::from_millis(config.initial_delay_ms),
            Duration::from_millis(config.poll_interval_ms),
            Duration::from_millis(config.attempt_timeout_ms),
        ) {
            let elapsed_ms = started.elapsed().as_millis() as u64;
            debug!(
                used_advanced_copy = advanced,
                elapsed_ms,
                len = text.len(),
                "Captured PoE 2 item text from clipboard"
            );
            return Ok(ClipboardCaptureOutcome {
                text,
                used_advanced_copy: advanced,
                elapsed_ms,
            });
        }

        debug!(
            advanced,
            timeout_ms = config.attempt_timeout_ms,
            "Copy attempt timed out without item text"
        );
    }

    Err(PlatformError::Clipboard(
        "timed out waiting for PoE 2 item text (hover an item in-game and check UIPI elevation)"
            .to_owned(),
    ))
}

fn poll_for_item_text(
    clipboard: &mut Clipboard,
    initial_delay: Duration,
    poll_interval: Duration,
    timeout: Duration,
) -> Option<String> {
    let attempt_start = Instant::now();
    if !initial_delay.is_zero() {
        thread::sleep(initial_delay);
    }

    loop {
        if let Ok(text) = clipboard.get_text()
            && is_poe_item_text(&text)
        {
            return Some(text);
        }

        if attempt_start.elapsed() >= timeout {
            return None;
        }

        thread::sleep(poll_interval);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_en_and_ru_item_headers() {
        assert!(is_poe_item_text("Item Class: Bows\nRarity: Rare\n"));
        assert!(is_poe_item_text("\u{200b}Rarity: Gem\nMirage Archer\n"));
        assert!(is_poe_item_text("Класс предмета: Луки\nРедкость: Редкий\n"));
        assert!(is_poe_item_text("Редкость: Камень\nПризрачный лучник\n"));
        assert!(!is_poe_item_text("https://pathofexile.com/trade2"));
        assert!(!is_poe_item_text(""));
    }
}
