//! Windows system integration layer for PoQoL:
//! - Win32 overlay window flags (`WS_EX_NOACTIVATE`, `WS_EX_TOPMOST`, `WS_EX_LAYERED`, `WS_EX_TRANSPARENT`)
//! - Game window & process detection (`PathOfExile*`) + PID-based fail-open focus gate
//! - Process elevation / administrator mismatch detection (UIPI)
//! - Safe clipboard capture cycle (`Ctrl+Alt+C` with `Ctrl+C` fallback + restore)
//! - Global hotkeys (`global-hotkey`)
//! - System tray icon and menu (`tray-icon`)

pub mod clipboard;
pub mod elevation;
pub mod game_window;
pub mod hotkey;
pub mod input;
pub mod overlay;
pub mod tray;

use thiserror::Error;

/// Platform-level errors returned by Windows overlay and input utilities.
#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("operation is only supported on Windows")]
    UnsupportedPlatform,
    #[error("invalid or unsupported window handle")]
    InvalidWindowHandle,
    #[error("Win32 API call failed: {0}")]
    Win32(String),
    #[error("clipboard error: {0}")]
    Clipboard(String),
    #[error("input emulation error: {0}")]
    Input(String),
    #[error("hotkey error: {0}")]
    Hotkey(String),
    #[error("tray error: {0}")]
    Tray(String),
}

/// Send + Sync wrapper around a raw Win32 `HWND` pointer value.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Hwnd(pub isize);

impl Hwnd {
    /// Creates an [`Hwnd`] from a non-zero raw handle value.
    #[must_use]
    pub const fn new(raw: isize) -> Option<Self> {
        if raw == 0 { None } else { Some(Self(raw)) }
    }

    /// Returns the raw integer handle value.
    #[must_use]
    pub const fn as_raw(self) -> isize {
        self.0
    }

    /// Extracts a Win32 [`Hwnd`] from a `raw_window_handle::RawWindowHandle`.
    pub fn from_raw_window_handle(
        handle: raw_window_handle::RawWindowHandle,
    ) -> Result<Self, PlatformError> {
        match handle {
            raw_window_handle::RawWindowHandle::Win32(win32) => Ok(Self(win32.hwnd.get())),
            _ => Err(PlatformError::InvalidWindowHandle),
        }
    }
}

/// Screen-space rectangle in physical pixels.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ScreenRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl ScreenRect {
    /// Returns true if both dimensions are strictly positive.
    #[must_use]
    pub const fn is_non_empty(self) -> bool {
        self.width > 0 && self.height > 0
    }
}
