//! Low-level Windows keyboard input helpers built directly on Win32 `SendInput`.
//!
//! Strictly adheres to GGG ToS: only single-action local UI copy/paste helpers
//! (`Ctrl+Alt+C` / `Ctrl+C` for item inspection).

use crate::PlatformError;

#[cfg(windows)]
mod imp {
    use std::mem::size_of;
    use std::thread;
    use std::time::Duration;

    use tracing::debug;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
        KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_C, VK_F, VK_LCONTROL, VK_LMENU, VK_LSHIFT,
        VK_LWIN, VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_V,
    };

    use crate::PlatformError;

    fn is_vk_down(vk: VIRTUAL_KEY) -> bool {
        // SAFETY: `GetAsyncKeyState` is thread-safe and accepts any virtual key code.
        (unsafe { GetAsyncKeyState(i32::from(vk.0)) } as u16 & 0x8000) != 0
    }

    fn key_input(vk: VIRTUAL_KEY, key_up: bool) -> INPUT {
        let flags = if key_up {
            KEYEVENTF_KEYUP
        } else {
            KEYBD_EVENT_FLAGS(0)
        };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        }
    }

    fn dispatch_inputs(inputs: &[INPUT]) -> Result<(), PlatformError> {
        if inputs.is_empty() {
            return Ok(());
        }
        // SAFETY: `inputs` is a valid contiguous slice of initialized `INPUT` structs.
        let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
        if sent as usize != inputs.len() {
            return Err(PlatformError::Input(format!(
                "SendInput delivered {sent}/{} keyboard events (UIPI or desktop lock?)",
                inputs.len()
            )));
        }
        Ok(())
    }

    fn release_modifiers(vks: &[VIRTUAL_KEY]) -> Result<(), PlatformError> {
        let cleanup: Vec<INPUT> = vks
            .iter()
            .copied()
            .filter(|&vk| is_vk_down(vk))
            .map(|vk| key_input(vk, true))
            .collect();
        if !cleanup.is_empty() {
            dispatch_inputs(&cleanup)?;
            thread::sleep(Duration::from_millis(8));
        }
        Ok(())
    }

    fn send_ctrl_key_chord(key: VIRTUAL_KEY) -> Result<(), PlatformError> {
        let inputs_down = [key_input(VK_LCONTROL, false), key_input(key, false)];
        dispatch_inputs(&inputs_down)?;
        thread::sleep(Duration::from_millis(18));
        let inputs_up = [key_input(key, true), key_input(VK_LCONTROL, true)];
        dispatch_inputs(&inputs_up)
    }

    fn tap_key(key: VIRTUAL_KEY) -> Result<(), PlatformError> {
        dispatch_inputs(&[key_input(key, false)])?;
        thread::sleep(Duration::from_millis(16));
        dispatch_inputs(&[key_input(key, true)])
    }

    /// Emulates `Ctrl+Alt+C` (when `advanced == true`) or `Ctrl+C` (when `advanced == false`)
    /// so Path of Exile 2 copies the hovered item's text to the clipboard.
    pub fn send_copy_item_shortcut(advanced: bool) -> Result<(), PlatformError> {
        if advanced {
            release_modifiers(&[VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN])?;
        } else {
            release_modifiers(&[VK_LSHIFT, VK_RSHIFT, VK_LWIN, VK_RWIN, VK_LMENU, VK_RMENU])?;
        }

        let ctrl_already_down = is_vk_down(VK_LCONTROL) || is_vk_down(VK_RCONTROL);
        let alt_already_down = is_vk_down(VK_LMENU) || is_vk_down(VK_RMENU);

        let mut press = Vec::with_capacity(3);
        if !ctrl_already_down {
            press.push(key_input(VK_LCONTROL, false));
        }
        if advanced && !alt_already_down {
            press.push(key_input(VK_LMENU, false));
        }
        press.push(key_input(VK_C, false));
        dispatch_inputs(&press)?;

        // Hold briefly so PoE 2's input loop reliably registers the chord before release.
        thread::sleep(Duration::from_millis(18));

        let mut release = Vec::with_capacity(3);
        release.push(key_input(VK_C, true));
        if advanced && !alt_already_down {
            release.push(key_input(VK_LMENU, true));
        }
        if !ctrl_already_down {
            release.push(key_input(VK_LCONTROL, true));
        }
        dispatch_inputs(&release)?;

        debug!(
            advanced,
            ctrl_already_down, alt_already_down, "Emulated item copy shortcut"
        );
        Ok(())
    }

    /// Emulates `Ctrl+F` -> `Ctrl+V` inside Path of Exile 2 to populate the in-game search bar.
    pub fn send_search_paste_shortcut() -> Result<(), PlatformError> {
        release_modifiers(&[
            VK_LSHIFT,
            VK_RSHIFT,
            VK_LMENU,
            VK_RMENU,
            VK_LWIN,
            VK_RWIN,
            VK_LCONTROL,
            VK_RCONTROL,
        ])?;
        send_ctrl_key_chord(VK_F)?;
        thread::sleep(Duration::from_millis(45));
        send_ctrl_key_chord(VK_V)?;
        debug!("Emulated Ctrl+F -> Ctrl+V search paste shortcut");
        Ok(())
    }

    /// Emulates `Enter` -> `Ctrl+V` -> `Enter` inside Path of Exile 2 to send one chat command/reply.
    pub fn send_chat_paste_and_enter() -> Result<(), PlatformError> {
        release_modifiers(&[
            VK_LSHIFT,
            VK_RSHIFT,
            VK_LMENU,
            VK_RMENU,
            VK_LWIN,
            VK_RWIN,
            VK_LCONTROL,
            VK_RCONTROL,
        ])?;
        tap_key(VK_RETURN)?;
        thread::sleep(Duration::from_millis(35));
        send_ctrl_key_chord(VK_V)?;
        thread::sleep(Duration::from_millis(25));
        tap_key(VK_RETURN)?;
        debug!("Emulated Enter -> Ctrl+V -> Enter chat macro");
        Ok(())
    }
}

/// Emulates `Ctrl+Alt+C` (`advanced = true`) or `Ctrl+C` (`advanced = false`) via Win32 `SendInput`.
pub fn send_copy_item_shortcut(advanced: bool) -> Result<(), PlatformError> {
    #[cfg(windows)]
    {
        imp::send_copy_item_shortcut(advanced)
    }
    #[cfg(not(windows))]
    {
        let _ = advanced;
        Err(PlatformError::UnsupportedPlatform)
    }
}

/// Emulates `Ctrl+F` followed by `Ctrl+V` via Win32 `SendInput`.
pub fn send_search_paste_shortcut() -> Result<(), PlatformError> {
    #[cfg(windows)]
    {
        imp::send_search_paste_shortcut()
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::UnsupportedPlatform)
    }
}

/// Emulates `Enter` -> `Ctrl+V` -> `Enter` via Win32 `SendInput` (1 action = 1 chat line).
pub fn send_chat_paste_and_enter() -> Result<(), PlatformError> {
    #[cfg(windows)]
    {
        imp::send_chat_paste_and_enter()
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::UnsupportedPlatform)
    }
}
