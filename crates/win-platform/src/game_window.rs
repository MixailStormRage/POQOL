//! Path of Exile 2 process/window detection (`PathOfExile*`) and PID-based fail-open focus gate.
//!
//! Adapted from the battle-tested `GameWindow.cs` strategy:
//! - Prefer process-prefix matching (`PathOfExile*`) over localized window titles.
//! - Fallback to exact case-insensitive window title (`"Path of Exile 2"`, `"Path of Exile"`).
//! - Evaluate foreground focus by PID (not exact HWND) so multi-window / borderless child windows
//!   and our own overlay process never trigger false unfocus flaps.
//! - Fail-open when foreground HWND or PIDs cannot be resolved.

use crate::{Hwnd, PlatformError, ScreenRect};

/// Case-insensitive executable prefix used by PoE 1 & PoE 2 clients (Standalone, Steam, EGS, etc.).
pub const POE_PROCESS_PREFIX: &str = "pathofexile";

/// Exact case-insensitive top-level window titles accepted as a fallback.
pub const POE_WINDOW_TITLES: &[&str] = &["path of exile 2", "path of exile"];

/// Information about a detected running Path of Exile window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameWindowInfo {
    pub hwnd: Hwnd,
    pub pid: u32,
    pub process_name: String,
    pub title: String,
    pub client_bounds: ScreenRect,
    pub window_bounds: ScreenRect,
    pub is_foreground: bool,
    pub source: String,
}

/// Information about the currently focused foreground window on the desktop.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ForegroundInfo {
    pub hwnd: Option<Hwnd>,
    pub pid: Option<u32>,
    pub process_name: String,
    pub title: String,
}

/// Result of evaluating the PID-based fail-open focus gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusGateState {
    /// No `PathOfExile*` process is currently running.
    GameNotRunning,
    /// A `PathOfExile*` process is running and holds foreground focus.
    GameForeground,
    /// A `PathOfExile*` process is running and our own overlay process holds foreground focus.
    OverlayForeground,
    /// A `PathOfExile*` process is running, but an unrelated application holds foreground focus.
    OtherAppForeground,
    /// Foreground / PID / window lookup was inconclusive; fail-open allows the overlay to stay active.
    FailOpen,
}

impl FocusGateState {
    /// Whether the focus gate permits the overlay to remain visible when `follow_game_focus` is active.
    #[must_use]
    pub const fn allows_overlay(self) -> bool {
        !matches!(self, Self::OtherAppForeground)
    }
}

/// Complete diagnostic snapshot produced by [`evaluate_focus_gate`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FocusGateReport {
    pub game_running: bool,
    pub game_pid: Option<u32>,
    pub game_process_name: Option<String>,
    pub game_window: Option<GameWindowInfo>,
    pub foreground: ForegroundInfo,
    pub state: FocusGateState,
}

/// Checks if a process executable name (with or without `.exe`) matches `PathOfExile*`.
#[must_use]
pub fn is_poe_process_name(name: &str) -> bool {
    let trimmed = name.trim();
    let stem = trimmed
        .strip_suffix(".exe")
        .or_else(|| trimmed.strip_suffix(".EXE"))
        .unwrap_or(trimmed);
    stem.to_ascii_lowercase().starts_with(POE_PROCESS_PREFIX)
}

/// Checks if a top-level window title exactly matches a Path of Exile client title.
#[must_use]
pub fn is_poe_window_title(title: &str) -> bool {
    let normalized = title.trim().to_ascii_lowercase();
    POE_WINDOW_TITLES.contains(&normalized.as_str())
}

/// Pure fail-open PID focus gate decision logic (unit-testable across platforms).
#[must_use]
pub const fn evaluate_pid_focus_gate(
    game_running: bool,
    game_hwnd: Option<Hwnd>,
    game_pid: Option<u32>,
    fg_hwnd: Option<Hwnd>,
    fg_pid: Option<u32>,
    self_pid: u32,
) -> FocusGateState {
    if !game_running {
        return FocusGateState::GameNotRunning;
    }

    let Some(fg_h) = fg_hwnd else {
        return FocusGateState::FailOpen;
    };

    if let Some(game_h) = game_hwnd
        && fg_h.0 == game_h.0
    {
        return FocusGateState::GameForeground;
    }

    let (Some(g_pid), Some(f_pid)) = (game_pid, fg_pid) else {
        return FocusGateState::FailOpen;
    };

    if g_pid == 0 || f_pid == 0 {
        return FocusGateState::FailOpen;
    }

    if f_pid == self_pid {
        return FocusGateState::OverlayForeground;
    }

    if f_pid == g_pid {
        return FocusGateState::GameForeground;
    }

    FocusGateState::OtherAppForeground
}

#[cfg(windows)]
mod imp {
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, RECT};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClientRect, GetForegroundWindow, GetWindowRect, GetWindowTextLengthW,
        GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE,
        SetForegroundWindow, ShowWindow,
    };
    use windows::core::{BOOL, PWSTR};

    use super::{
        FocusGateReport, ForegroundInfo, GameWindowInfo, evaluate_pid_focus_gate,
        is_poe_process_name, is_poe_window_title,
    };
    use crate::{Hwnd, PlatformError, ScreenRect};

    fn list_poe_processes() -> Result<HashMap<u32, String>, PlatformError> {
        // SAFETY: Standard Win32 ToolHelp process snapshot call.
        let snapshot =
            unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }.map_err(|err| {
                PlatformError::Win32(format!("CreateToolhelp32Snapshot failed: {err}"))
            })?;

        let mut map = HashMap::new();
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        // SAFETY: `snapshot` is valid and `entry.dwSize` is initialized.
        let mut has_entry = unsafe { Process32FirstW(snapshot, &mut entry) }.is_ok();
        while has_entry {
            let exe_len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let exe_name = String::from_utf16_lossy(&entry.szExeFile[..exe_len]);
            if is_poe_process_name(&exe_name) {
                map.insert(entry.th32ProcessID, exe_name);
            }
            // SAFETY: Continuing enumeration on valid snapshot handle.
            has_entry = unsafe { Process32NextW(snapshot, &mut entry) }.is_ok();
        }

        // SAFETY: Closing valid snapshot handle.
        let _ = unsafe { CloseHandle(snapshot) };
        Ok(map)
    }

    fn get_window_title(hwnd: HWND) -> String {
        // SAFETY: Valid Win32 HWND.
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        // SAFETY: Buffer has room for `len + 1` UTF-16 code units.
        let copied = unsafe { GetWindowTextW(hwnd, &mut buf) };
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
            .trim()
            .to_owned()
    }

    fn get_window_pid(hwnd: HWND) -> u32 {
        let mut pid = 0u32;
        // SAFETY: Valid Win32 HWND and out-pointer.
        unsafe {
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
        }
        pid
    }

    fn get_process_name_by_pid(pid: u32) -> Option<String> {
        if pid == 0 {
            return None;
        }
        // SAFETY: Requesting limited query access only; returns Err on access denied.
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;

        let mut buf = vec![0u16; 512];
        let mut size = buf.len() as u32;
        // SAFETY: Valid process handle and buffer length.
        let ok = unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut size,
            )
        };
        // SAFETY: Always close the opened process handle.
        let _ = unsafe { CloseHandle(handle) };

        if ok.is_err() || size == 0 {
            return None;
        }

        let full_path = String::from_utf16_lossy(&buf[..size as usize]);
        let file_name = full_path
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(&full_path)
            .to_owned();
        Some(file_name)
    }

    fn get_client_bounds(hwnd: HWND) -> Option<ScreenRect> {
        let mut rc = RECT::default();
        // SAFETY: Valid HWND and RECT out-pointer.
        unsafe { GetClientRect(hwnd, &mut rc) }.ok()?;

        let mut origin = POINT {
            x: rc.left,
            y: rc.top,
        };
        // SAFETY: Valid HWND and POINT pointer.
        if !unsafe { ClientToScreen(hwnd, &mut origin) }.as_bool() {
            return None;
        }

        let rect = ScreenRect {
            x: origin.x,
            y: origin.y,
            width: rc.right - rc.left,
            height: rc.bottom - rc.top,
        };
        rect.is_non_empty().then_some(rect)
    }

    fn get_window_bounds(hwnd: HWND) -> ScreenRect {
        let mut rc = RECT::default();
        // SAFETY: Valid HWND and RECT out-pointer.
        if unsafe { GetWindowRect(hwnd, &mut rc) }.is_ok() {
            ScreenRect {
                x: rc.left,
                y: rc.top,
                width: rc.right - rc.left,
                height: rc.bottom - rc.top,
            }
        } else {
            ScreenRect::default()
        }
    }

    struct EnumSearchState<'a> {
        poe_procs: &'a HashMap<u32, String>,
        best_by_process: Option<(HWND, u32, String, String, ScreenRect, i64)>,
        best_by_title: Option<(HWND, u32, String, ScreenRect, i64)>,
    }

    unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let state_ptr = lparam.0 as *mut EnumSearchState<'_>;
        if state_ptr.is_null() {
            return BOOL(0);
        }

        // SAFETY: `EnumWindows` passes back our stack-pinned `EnumSearchState` pointer synchronously.
        let state = unsafe { &mut *state_ptr };

        // SAFETY: Standard Win32 visibility/minimized checks.
        if !unsafe { IsWindowVisible(hwnd) }.as_bool() || unsafe { IsIconic(hwnd) }.as_bool() {
            return BOOL(1);
        }

        let Some(client) = get_client_bounds(hwnd) else {
            return BOOL(1);
        };
        let area = i64::from(client.width) * i64::from(client.height);
        let pid = get_window_pid(hwnd);

        if let Some(proc_name) = state.poe_procs.get(&pid) {
            let replace = state
                .best_by_process
                .as_ref()
                .is_none_or(|(_, _, _, _, _, prev_area)| area > *prev_area);
            if replace {
                let title = get_window_title(hwnd);
                state.best_by_process = Some((hwnd, pid, proc_name.clone(), title, client, area));
            }
            return BOOL(1);
        }

        let title = get_window_title(hwnd);
        if is_poe_window_title(&title) {
            let replace = state
                .best_by_title
                .as_ref()
                .is_none_or(|(_, _, _, _, prev_area)| area > *prev_area);
            if replace {
                state.best_by_title = Some((hwnd, pid, title, client, area));
            }
        }

        BOOL(1)
    }

    pub fn describe_foreground() -> ForegroundInfo {
        // SAFETY: Standard Win32 foreground window query.
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() {
            return ForegroundInfo {
                hwnd: None,
                pid: None,
                process_name: "<none>".to_owned(),
                title: String::new(),
            };
        }

        let pid = get_window_pid(fg);
        let process_name = get_process_name_by_pid(pid).unwrap_or_else(|| "?".to_owned());
        let title = get_window_title(fg);

        ForegroundInfo {
            hwnd: Hwnd::new(fg.0 as isize),
            pid: (pid != 0).then_some(pid),
            process_name,
            title,
        }
    }

    pub fn is_game_process_running() -> Result<bool, PlatformError> {
        let procs = list_poe_processes()?;
        Ok(!procs.is_empty())
    }

    pub fn evaluate_focus_gate() -> FocusGateReport {
        // SAFETY: Always safe to query current PID.
        let self_pid = unsafe { GetCurrentProcessId() };
        let foreground = describe_foreground();

        // Fail-open if ToolHelp snapshot momentarily fails under heavy process churn.
        let (poe_procs, snapshot_failed) = match list_poe_processes() {
            Ok(procs) => (procs, false),
            Err(_) => (HashMap::new(), true),
        };

        let mut search = EnumSearchState {
            poe_procs: &poe_procs,
            best_by_process: None,
            best_by_title: None,
        };

        // SAFETY: `EnumWindows` invokes `enum_windows_proc` synchronously before returning.
        let _ = unsafe {
            EnumWindows(
                Some(enum_windows_proc),
                LPARAM(&mut search as *mut EnumSearchState<'_> as isize),
            )
        };

        let found_window = if let Some((hwnd, pid, proc_name, title, client_bounds, _)) =
            search.best_by_process
        {
            Some((
                Hwnd(hwnd.0 as isize),
                pid,
                proc_name.clone(),
                title,
                client_bounds,
                get_window_bounds(hwnd),
                format!("process:{proc_name}"),
            ))
        } else {
            search
                .best_by_title
                .map(|(hwnd, pid, title, client_bounds, _)| {
                    let proc_name = get_process_name_by_pid(pid).unwrap_or_else(|| "?".to_owned());
                    (
                        Hwnd(hwnd.0 as isize),
                        pid,
                        proc_name,
                        title,
                        client_bounds,
                        get_window_bounds(hwnd),
                        "title".to_owned(),
                    )
                })
        };

        let game_running = snapshot_failed || !poe_procs.is_empty() || found_window.is_some();

        let (game_pid, game_process_name) =
            if let Some((_, pid, ref proc_name, _, _, _, _)) = found_window {
                (Some(pid), Some(proc_name.clone()))
            } else if let Some((&pid, proc_name)) = poe_procs.iter().next() {
                (Some(pid), Some(proc_name.clone()))
            } else {
                (None, None)
            };

        let game_hwnd = found_window.as_ref().map(|(h, ..)| *h);
        let state = evaluate_pid_focus_gate(
            game_running,
            game_hwnd,
            game_pid,
            foreground.hwnd,
            foreground.pid,
            self_pid,
        );

        let is_foreground = state.allows_overlay();
        let game_window = found_window.map(
            |(hwnd, pid, process_name, title, client_bounds, window_bounds, source)| {
                GameWindowInfo {
                    hwnd,
                    pid,
                    process_name,
                    title,
                    client_bounds,
                    window_bounds,
                    is_foreground,
                    source,
                }
            },
        );

        FocusGateReport {
            game_running,
            game_pid,
            game_process_name,
            game_window,
            foreground,
            state,
        }
    }

    pub fn find_game_window() -> Option<GameWindowInfo> {
        evaluate_focus_gate().game_window
    }

    pub fn focus_game_window(hwnd: Hwnd) -> Result<(), PlatformError> {
        let raw = HWND(hwnd.as_raw() as *mut c_void);
        if raw.0.is_null() {
            return Err(PlatformError::InvalidWindowHandle);
        }
        // SAFETY: `raw` is a validated non-null top-level game window HWND.
        if unsafe { IsIconic(raw) }.as_bool() {
            // SAFETY: Restore minimized game window before bringing it to foreground.
            let _ = unsafe { ShowWindow(raw, SW_RESTORE) };
        }
        // SAFETY: Foreground switch triggered explicitly by user's Paste-to-Game action.
        if !unsafe { SetForegroundWindow(raw) }.as_bool() {
            return Err(PlatformError::Win32(
                "SetForegroundWindow failed (foreground lock or UIPI restriction)".to_owned(),
            ));
        }
        Ok(())
    }

    #[allow(dead_code)]
    fn _assert_hwnd_roundtrip(hwnd: Hwnd) -> HWND {
        HWND(hwnd.as_raw() as *mut c_void)
    }
}

/// Returns true if any `PathOfExile*` process is currently running.
pub fn is_game_process_running() -> Result<bool, PlatformError> {
    #[cfg(windows)]
    {
        imp::is_game_process_running()
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::UnsupportedPlatform)
    }
}

/// Finds a visible, non-minimized Path of Exile window if present.
#[must_use]
pub fn find_game_window() -> Option<GameWindowInfo> {
    #[cfg(windows)]
    {
        imp::find_game_window()
    }
    #[cfg(not(windows))]
    {
        None
    }
}

/// Brings the target Path of Exile window to the foreground (restoring it if minimized).
pub fn focus_game_window(hwnd: Hwnd) -> Result<(), PlatformError> {
    #[cfg(windows)]
    {
        imp::focus_game_window(hwnd)
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        Err(PlatformError::UnsupportedPlatform)
    }
}

/// Describes the currently active foreground window on the desktop.
#[must_use]
pub fn describe_foreground() -> ForegroundInfo {
    #[cfg(windows)]
    {
        imp::describe_foreground()
    }
    #[cfg(not(windows))]
    {
        ForegroundInfo::default()
    }
}

/// Evaluates the full process/window detector and PID-based fail-open focus gate.
#[must_use]
pub fn evaluate_focus_gate() -> FocusGateReport {
    #[cfg(windows)]
    {
        imp::evaluate_focus_gate()
    }
    #[cfg(not(windows))]
    {
        FocusGateReport {
            game_running: false,
            game_pid: None,
            game_process_name: None,
            game_window: None,
            foreground: ForegroundInfo::default(),
            state: FocusGateState::GameNotRunning,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_poe_process_names() {
        assert!(is_poe_process_name("PathOfExile.exe"));
        assert!(is_poe_process_name("PathOfExileSteam.exe"));
        assert!(is_poe_process_name("PathOfExile_x64.exe"));
        assert!(is_poe_process_name("pathofexile_kg"));
        assert!(!is_poe_process_name("chrome.exe"));
        assert!(!is_poe_process_name("poqol.exe"));
    }

    #[test]
    fn matches_exact_poe_titles_only() {
        assert!(is_poe_window_title("Path of Exile 2"));
        assert!(is_poe_window_title("path of exile"));
        assert!(!is_poe_window_title(
            "Path of Exile 2 Trade - Google Chrome"
        ));
        assert!(!is_poe_window_title("PoQoL"));
    }

    #[test]
    fn focus_gate_is_pid_based_and_fail_open() {
        let game_hwnd = Some(Hwnd(0x100));
        let child_hwnd = Some(Hwnd(0x200));
        let other_hwnd = Some(Hwnd(0x300));

        // Game not running -> GameNotRunning
        assert_eq!(
            evaluate_pid_focus_gate(false, None, None, other_hwnd, Some(999), 50),
            FocusGateState::GameNotRunning
        );

        // Same PID, different HWND (borderless/auxiliary child) -> GameForeground
        assert_eq!(
            evaluate_pid_focus_gate(true, game_hwnd, Some(1000), child_hwnd, Some(1000), 50),
            FocusGateState::GameForeground
        );

        // Our own overlay process holds focus -> OverlayForeground (no flap)
        assert_eq!(
            evaluate_pid_focus_gate(true, game_hwnd, Some(1000), other_hwnd, Some(50), 50),
            FocusGateState::OverlayForeground
        );

        // Third-party app holds focus -> OtherAppForeground
        assert_eq!(
            evaluate_pid_focus_gate(true, game_hwnd, Some(1000), other_hwnd, Some(777), 50),
            FocusGateState::OtherAppForeground
        );
        assert!(!FocusGateState::OtherAppForeground.allows_overlay());

        // Missing foreground or PID -> FailOpen (stays allowed)
        assert_eq!(
            evaluate_pid_focus_gate(true, game_hwnd, Some(1000), None, None, 50),
            FocusGateState::FailOpen
        );
        assert!(FocusGateState::FailOpen.allows_overlay());
    }
}
