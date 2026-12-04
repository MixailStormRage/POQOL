//! Windows system integration layer for PoQoL:
//! - Win32 overlay window flags (`WS_EX_NOACTIVATE`, `WS_EX_TOPMOST`, `WS_EX_TRANSPARENT`)
//! - Global hotkeys (`global-hotkey`)
//! - Clipboard access (`arboard`)
//! - Input emulation (`enigo`)
//! - System tray icon (`tray-icon`)

use thiserror::Error;

/// Platform-level errors returned by Windows overlay and input utilities.
#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("operation is only supported on Windows")]
    UnsupportedPlatform,
    #[error("Win32 API call failed: {0}")]
    Win32(String),
    #[error("clipboard error: {0}")]
    Clipboard(String),
    #[error("hotkey registration error: {0}")]
    Hotkey(String),
}
