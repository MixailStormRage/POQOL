//! Windows administrator / UAC elevation checks and UIPI mismatch diagnostics.

use crate::PlatformError;

/// Elevation diagnostic comparing PoQoL against the detected Path of Exile 2 process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ElevationReport {
    /// Whether PoQoL itself is running with elevated (Administrator) privileges.
    pub overlay_elevated: bool,
    /// Whether the target game process is elevated (`None` if game not running or inaccessible).
    pub game_elevated: Option<bool>,
    /// True if PoE 2 appears to run elevated while PoQoL is running non-elevated (UIPI conflict).
    pub uipi_mismatch: bool,
    /// Human-readable status detail for the Troubleshooting panel.
    pub detail: String,
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::mem::size_of;

    use windows::Win32::Foundation::{CloseHandle, ERROR_ACCESS_DENIED, HANDLE};
    use windows::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    use super::ElevationReport;
    use crate::PlatformError;

    fn query_token_elevation(process_handle: HANDLE) -> Result<bool, windows::core::Error> {
        let mut token = HANDLE::default();
        // SAFETY: Valid process handle; token handle is closed before returning.
        unsafe { OpenProcessToken(process_handle, TOKEN_QUERY, &mut token) }?;

        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned_len = 0u32;
        // SAFETY: `elevation` buffer matches `size_of::<TOKEN_ELEVATION>()`.
        let result = unsafe {
            GetTokenInformation(
                token,
                TokenElevation,
                Some((&mut elevation as *mut TOKEN_ELEVATION).cast::<c_void>()),
                size_of::<TOKEN_ELEVATION>() as u32,
                &mut returned_len,
            )
        };

        // SAFETY: Closing valid token handle.
        let _ = unsafe { CloseHandle(token) };

        result?;
        Ok(elevation.TokenIsElevated != 0)
    }

    pub fn is_current_process_elevated() -> Result<bool, PlatformError> {
        // SAFETY: Pseudo-handle returned by `GetCurrentProcess` does not need to be closed.
        let current = unsafe { GetCurrentProcess() };
        query_token_elevation(current)
            .map_err(|err| PlatformError::Win32(format!("TokenElevation query failed: {err}")))
    }

    pub fn inspect_elevation(game_pid: Option<u32>) -> ElevationReport {
        let overlay_elevated = is_current_process_elevated().unwrap_or(false);

        let Some(pid) = game_pid else {
            return ElevationReport {
                overlay_elevated,
                game_elevated: None,
                uipi_mismatch: false,
                detail: if overlay_elevated {
                    "PoQoL: Administrator • PoE 2 not running".to_owned()
                } else {
                    "PoQoL: Standard user • PoE 2 not running".to_owned()
                },
            };
        };

        // SAFETY: Opening target process with minimal query access.
        match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
            Ok(handle) => {
                let token_res = query_token_elevation(handle);
                // SAFETY: Closing opened process handle.
                let _ = unsafe { CloseHandle(handle) };

                match token_res {
                    Ok(game_elevated) => {
                        let uipi_mismatch = game_elevated && !overlay_elevated;
                        let detail = if uipi_mismatch {
                            "UIPI mismatch: PoE 2 runs as Administrator while PoQoL does not. Global hotkeys and input may be blocked.".to_owned()
                        } else if game_elevated && overlay_elevated {
                            "OK: Both PoQoL and PoE 2 run as Administrator".to_owned()
                        } else if overlay_elevated {
                            "OK: PoQoL runs as Administrator, PoE 2 runs as Standard user".to_owned()
                        } else {
                            "OK: Both PoQoL and PoE 2 run as Standard user".to_owned()
                        };
                        ElevationReport {
                            overlay_elevated,
                            game_elevated: Some(game_elevated),
                            uipi_mismatch,
                            detail,
                        }
                    }
                    Err(err) if err.code() == ERROR_ACCESS_DENIED.to_hresult() && !overlay_elevated => {
                        ElevationReport {
                            overlay_elevated,
                            game_elevated: Some(true),
                            uipi_mismatch: true,
                            detail: "UIPI mismatch (Access Denied): PoE 2 is likely running as Administrator while PoQoL is not.".to_owned(),
                        }
                    }
                    Err(err) => ElevationReport {
                        overlay_elevated,
                        game_elevated: None,
                        uipi_mismatch: false,
                        detail: format!("Could not query PoE 2 token elevation: {err}"),
                    },
                }
            }
            Err(err) if err.code() == ERROR_ACCESS_DENIED.to_hresult() && !overlay_elevated => {
                ElevationReport {
                    overlay_elevated,
                    game_elevated: Some(true),
                    uipi_mismatch: true,
                    detail: "UIPI mismatch (Access Denied): PoE 2 appears to run as Administrator while PoQoL is Standard user.".to_owned(),
                }
            }
            Err(err) => ElevationReport {
                overlay_elevated,
                game_elevated: None,
                uipi_mismatch: false,
                detail: format!("Could not inspect PoE 2 process ({pid}): {err}"),
            },
        }
    }
}

/// Returns whether the current PoQoL process is running with elevated (Administrator) privileges.
pub fn is_current_process_elevated() -> Result<bool, PlatformError> {
    #[cfg(windows)]
    {
        imp::is_current_process_elevated()
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::UnsupportedPlatform)
    }
}

/// Compares PoQoL's elevation level with an optional Path of Exile 2 PID to detect UIPI mismatches.
#[must_use]
pub fn inspect_elevation(game_pid: Option<u32>) -> ElevationReport {
    #[cfg(windows)]
    {
        imp::inspect_elevation(game_pid)
    }
    #[cfg(not(windows))]
    {
        let _ = game_pid;
        ElevationReport {
            overlay_elevated: false,
            game_elevated: None,
            uipi_mismatch: false,
            detail: "Unsupported platform".to_owned(),
        }
    }
}
