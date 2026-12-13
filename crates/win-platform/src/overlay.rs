//! Win32 overlay window styling (`WS_EX_NOACTIVATE`, `WS_EX_TOPMOST`, `WS_EX_LAYERED`,
//! `WS_EX_TRANSPARENT`) and subclass guard to preserve overlay flags across `winit` updates.

use crate::{Hwnd, PlatformError};

/// Desired Win32 extended styles for the PoQoL overlay window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayStyleOptions {
    /// Prevent the window from stealing foreground focus when shown or clicked.
    pub no_activate: bool,
    /// Keep the window above non-topmost windows (including Windowed Fullscreen games).
    pub topmost: bool,
    /// Hide the window from the Alt+Tab switcher and taskbar.
    pub tool_window: bool,
    /// Enable click-through (`WS_EX_LAYERED | WS_EX_TRANSPARENT`).
    pub click_through: bool,
}

impl Default for OverlayStyleOptions {
    fn default() -> Self {
        Self {
            no_activate: true,
            topmost: true,
            tool_window: true,
            click_through: false,
        }
    }
}

/// Live snapshot of Win32 extended styles read directly from `GWL_EXSTYLE`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct OverlayStyleSnapshot {
    pub raw_ex_style: u32,
    pub no_activate: bool,
    pub topmost: bool,
    pub layered: bool,
    pub transparent: bool,
    pub tool_window: bool,
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;

    use tracing::{debug, warn};
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, LWA_ALPHA, MA_NOACTIVATE,
        STYLESTRUCT, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, WM_MOUSEACTIVATE,
        WM_STYLECHANGING, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
        WS_EX_TRANSPARENT,
    };

    use super::{OverlayStyleOptions, OverlayStyleSnapshot};
    use crate::{Hwnd, PlatformError};

    const SUBCLASS_ID: usize = 0x504F_514F; // "POQO"

    #[inline]
    fn to_win32_hwnd(hwnd: Hwnd) -> HWND {
        HWND(hwnd.as_raw() as *mut c_void)
    }

    pub fn apply_overlay_styles(
        hwnd: Hwnd,
        options: OverlayStyleOptions,
    ) -> Result<(), PlatformError> {
        let win_hwnd = to_win32_hwnd(hwnd);

        // SAFETY: `win_hwnd` is a live window handle owned by the application's winit window.
        let current = unsafe { GetWindowLongPtrW(win_hwnd, GWL_EXSTYLE) } as u32;
        let mut next = current;

        if options.no_activate {
            next |= WS_EX_NOACTIVATE.0;
        } else {
            next &= !WS_EX_NOACTIVATE.0;
        }

        if options.topmost {
            next |= WS_EX_TOPMOST.0;
        } else {
            next &= !WS_EX_TOPMOST.0;
        }

        if options.tool_window {
            next |= WS_EX_TOOLWINDOW.0;
        } else {
            next &= !WS_EX_TOOLWINDOW.0;
        }

        // Always keep WS_EX_LAYERED enabled alongside LWA_ALPHA=255 so toggling WS_EX_TRANSPARENT
        // is instant and never causes the Win32 layered-window invisibility bug.
        next |= WS_EX_LAYERED.0;

        if options.click_through {
            next |= WS_EX_TRANSPARENT.0;
        } else {
            next &= !WS_EX_TRANSPARENT.0;
        }

        // SAFETY: Valid HWND and extended style bitmask.
        unsafe {
            SetWindowLongPtrW(win_hwnd, GWL_EXSTYLE, next as isize);
        }

        // Initialize layered alpha so DWM/Win32 always renders the layered window visibly.
        // SAFETY: Valid HWND with WS_EX_LAYERED applied.
        if let Err(err) =
            unsafe { SetLayeredWindowAttributes(win_hwnd, COLORREF(0), 255, LWA_ALPHA) }
        {
            warn!(error = %err, "SetLayeredWindowAttributes returned an error");
        }

        let insert_after = if options.topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };

        // SAFETY: Valid HWND; SWP_NOACTIVATE ensures z-order update does not steal game focus.
        unsafe {
            SetWindowPos(
                win_hwnd,
                Some(insert_after),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
        }
        .map_err(|err| PlatformError::Win32(format!("SetWindowPos failed: {err}")))?;

        debug!(
            hwnd = format_args!("{:#x}", hwnd.as_raw()),
            ex_style = format_args!("{next:#x}"),
            click_through = options.click_through,
            "Applied Win32 overlay styles"
        );

        Ok(())
    }

    pub fn set_click_through(hwnd: Hwnd, click_through: bool) -> Result<(), PlatformError> {
        let win_hwnd = to_win32_hwnd(hwnd);

        // SAFETY: Valid application HWND.
        let current = unsafe { GetWindowLongPtrW(win_hwnd, GWL_EXSTYLE) } as u32;
        let mut next = current | WS_EX_LAYERED.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOPMOST.0;

        if click_through {
            next |= WS_EX_TRANSPARENT.0;
        } else {
            next &= !WS_EX_TRANSPARENT.0;
        }

        // SAFETY: Valid HWND and GWL_EXSTYLE value.
        unsafe {
            SetWindowLongPtrW(win_hwnd, GWL_EXSTYLE, next as isize);
        }

        // Re-assert LWA_ALPHA=255 in case winit toggled WS_EX_LAYERED off and back on.
        // SAFETY: Valid HWND with WS_EX_LAYERED set.
        if let Err(err) =
            unsafe { SetLayeredWindowAttributes(win_hwnd, COLORREF(0), 255, LWA_ALPHA) }
        {
            warn!(error = %err, "SetLayeredWindowAttributes failed during click-through toggle");
        }

        // SAFETY: Flush cached style bits without stealing focus.
        unsafe {
            SetWindowPos(
                win_hwnd,
                Some(HWND_TOPMOST),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
        }
        .map_err(|err| PlatformError::Win32(format!("SetWindowPos failed: {err}")))?;

        Ok(())
    }

    pub fn read_overlay_style_flags(hwnd: Hwnd) -> Result<OverlayStyleSnapshot, PlatformError> {
        let win_hwnd = to_win32_hwnd(hwnd);

        // SAFETY: Valid application HWND.
        let raw = unsafe { GetWindowLongPtrW(win_hwnd, GWL_EXSTYLE) } as u32;

        Ok(OverlayStyleSnapshot {
            raw_ex_style: raw,
            no_activate: (raw & WS_EX_NOACTIVATE.0) != 0,
            topmost: (raw & WS_EX_TOPMOST.0) != 0,
            layered: (raw & WS_EX_LAYERED.0) != 0,
            transparent: (raw & WS_EX_TRANSPARENT.0) != 0,
            tool_window: (raw & WS_EX_TOOLWINDOW.0) != 0,
        })
    }

    /// Installs a Win32 window subclass that preserves `WS_EX_NOACTIVATE`, `WS_EX_TOOLWINDOW`,
    /// and `WS_EX_TOPMOST` when `winit` rewrites `GWL_EXSTYLE`, and prevents mouse clicks from
    /// activating the overlay window (`WM_MOUSEACTIVATE` -> `MA_NOACTIVATE`).
    pub fn install_overlay_subclass(hwnd: Hwnd) -> Result<(), PlatformError> {
        let win_hwnd = to_win32_hwnd(hwnd);

        // SAFETY: `overlay_subclass_proc` has the exact `SUBCLASSPROC` ABI and lives for `'static`.
        let ok =
            unsafe { SetWindowSubclass(win_hwnd, Some(overlay_subclass_proc), SUBCLASS_ID, 0) };
        if ok.as_bool() {
            debug!(
                hwnd = format_args!("{:#x}", hwnd.as_raw()),
                "Installed overlay Win32 subclass"
            );
            Ok(())
        } else {
            Err(PlatformError::Win32(
                "SetWindowSubclass returned FALSE".to_owned(),
            ))
        }
    }

    pub fn remove_overlay_subclass(hwnd: Hwnd) {
        let win_hwnd = to_win32_hwnd(hwnd);
        // SAFETY: Removing previously registered subclass ID on a valid HWND.
        let _ = unsafe { RemoveWindowSubclass(win_hwnd, Some(overlay_subclass_proc), SUBCLASS_ID) };
    }

    unsafe extern "system" fn overlay_subclass_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _uid_subclass: usize,
        _dw_ref_data: usize,
    ) -> LRESULT {
        match msg {
            WM_STYLECHANGING if wparam.0 == GWL_EXSTYLE.0 as usize => {
                let style_ptr = lparam.0 as *mut STYLESTRUCT;
                if !style_ptr.is_null() {
                    // SAFETY: Windows guarantees `lparam` points to a valid `STYLESTRUCT` for WM_STYLECHANGING.
                    unsafe {
                        (*style_ptr).styleNew |= WS_EX_NOACTIVATE.0
                            | WS_EX_TOOLWINDOW.0
                            | WS_EX_TOPMOST.0
                            | WS_EX_LAYERED.0;
                    }
                }
            }
            WM_MOUSEACTIVATE => {
                return LRESULT(MA_NOACTIVATE as isize);
            }
            _ => {}
        }

        // SAFETY: Forwarding message down the subclass chain.
        unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
    }
}

/// Applies Win32 extended styles (`WS_EX_NOACTIVATE`, `WS_EX_TOPMOST`, `WS_EX_LAYERED`,
/// optional `WS_EX_TRANSPARENT` and `WS_EX_TOOLWINDOW`) to the given window handle.
pub fn apply_overlay_styles(hwnd: Hwnd, options: OverlayStyleOptions) -> Result<(), PlatformError> {
    #[cfg(windows)]
    {
        imp::apply_overlay_styles(hwnd, options)
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, options);
        Err(PlatformError::UnsupportedPlatform)
    }
}

/// Toggles click-through (`WS_EX_TRANSPARENT`) while keeping `WS_EX_LAYERED`, `WS_EX_NOACTIVATE`,
/// `WS_EX_TOPMOST`, and `LWA_ALPHA=255` intact.
pub fn set_click_through(hwnd: Hwnd, click_through: bool) -> Result<(), PlatformError> {
    #[cfg(windows)]
    {
        imp::set_click_through(hwnd, click_through)
    }
    #[cfg(not(windows))]
    {
        let _ = (hwnd, click_through);
        Err(PlatformError::UnsupportedPlatform)
    }
}

/// Reads the live Win32 extended window style flags for diagnostics / Troubleshooting.
pub fn read_overlay_style_flags(hwnd: Hwnd) -> Result<OverlayStyleSnapshot, PlatformError> {
    #[cfg(windows)]
    {
        imp::read_overlay_style_flags(hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        Err(PlatformError::UnsupportedPlatform)
    }
}

/// Installs the Win32 subclass guard preserving overlay styles against `winit` style rewrites.
pub fn install_overlay_subclass(hwnd: Hwnd) -> Result<(), PlatformError> {
    #[cfg(windows)]
    {
        imp::install_overlay_subclass(hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        Err(PlatformError::UnsupportedPlatform)
    }
}

/// Removes the previously installed Win32 overlay subclass.
pub fn remove_overlay_subclass(hwnd: Hwnd) {
    #[cfg(windows)]
    {
        imp::remove_overlay_subclass(hwnd);
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
    }
}
