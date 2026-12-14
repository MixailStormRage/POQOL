//! Global hotkey parsing and registration via `global-hotkey`.

use std::collections::HashMap;
use std::fmt;

use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tracing::{info, warn};

use crate::PlatformError;

/// Logical actions bound to global hotkeys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum HotkeyAction {
    /// Show or hide the overlay window.
    ToggleOverlay,
    /// Toggle click-through (`WS_EX_TRANSPARENT`) mode.
    ToggleClickThrough,
    /// Capture and parse (price-check) the item currently hovered in Path of Exile 2.
    PriceCheck,
    /// Open the built-in regex generator tab.
    OpenRegex,
}

/// Diagnostic status for a single configured hotkey binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeyRegistrationStatus {
    pub action: HotkeyAction,
    pub binding: String,
    pub registered: bool,
    pub error: Option<String>,
}

/// Parses a human-readable hotkey string (e.g. `"Shift+Space"`, `"Ctrl+Shift+T"`, `"Alt+F1"`)
/// into a `global-hotkey` [`HotKey`].
pub fn parse_hotkey(spec: &str) -> Result<HotKey, PlatformError> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err(PlatformError::Hotkey("empty hotkey binding".to_owned()));
    }

    let mut modifiers = Modifiers::empty();
    let mut key_code: Option<Code> = None;

    for raw_token in trimmed.split('+') {
        let token = raw_token.trim();
        if token.is_empty() {
            return Err(PlatformError::Hotkey(format!(
                "invalid empty token in hotkey '{spec}'"
            )));
        }

        match token.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => modifiers |= Modifiers::CONTROL,
            "shift" => modifiers |= Modifiers::SHIFT,
            "alt" => modifiers |= Modifiers::ALT,
            "win" | "super" | "meta" => modifiers |= Modifiers::META,
            other => {
                if key_code.is_some() {
                    return Err(PlatformError::Hotkey(format!(
                        "multiple primary keys in hotkey '{spec}'"
                    )));
                }
                key_code = Some(parse_key_code(other).ok_or_else(|| {
                    PlatformError::Hotkey(format!("unsupported key '{token}' in hotkey '{spec}'"))
                })?);
            }
        }
    }

    let code = key_code.ok_or_else(|| {
        PlatformError::Hotkey(format!("missing primary key in hotkey binding '{spec}'"))
    })?;

    let mods = (!modifiers.is_empty()).then_some(modifiers);
    Ok(HotKey::new(mods, code))
}

fn parse_key_code(token: &str) -> Option<Code> {
    match token {
        "a" => Some(Code::KeyA),
        "b" => Some(Code::KeyB),
        "c" => Some(Code::KeyC),
        "d" => Some(Code::KeyD),
        "e" => Some(Code::KeyE),
        "f" => Some(Code::KeyF),
        "g" => Some(Code::KeyG),
        "h" => Some(Code::KeyH),
        "i" => Some(Code::KeyI),
        "j" => Some(Code::KeyJ),
        "k" => Some(Code::KeyK),
        "l" => Some(Code::KeyL),
        "m" => Some(Code::KeyM),
        "n" => Some(Code::KeyN),
        "o" => Some(Code::KeyO),
        "p" => Some(Code::KeyP),
        "q" => Some(Code::KeyQ),
        "r" => Some(Code::KeyR),
        "s" => Some(Code::KeyS),
        "t" => Some(Code::KeyT),
        "u" => Some(Code::KeyU),
        "v" => Some(Code::KeyV),
        "w" => Some(Code::KeyW),
        "x" => Some(Code::KeyX),
        "y" => Some(Code::KeyY),
        "z" => Some(Code::KeyZ),
        "0" => Some(Code::Digit0),
        "1" => Some(Code::Digit1),
        "2" => Some(Code::Digit2),
        "3" => Some(Code::Digit3),
        "4" => Some(Code::Digit4),
        "5" => Some(Code::Digit5),
        "6" => Some(Code::Digit6),
        "7" => Some(Code::Digit7),
        "8" => Some(Code::Digit8),
        "9" => Some(Code::Digit9),
        "f1" => Some(Code::F1),
        "f2" => Some(Code::F2),
        "f3" => Some(Code::F3),
        "f4" => Some(Code::F4),
        "f5" => Some(Code::F5),
        "f6" => Some(Code::F6),
        "f7" => Some(Code::F7),
        "f8" => Some(Code::F8),
        "f9" => Some(Code::F9),
        "f10" => Some(Code::F10),
        "f11" => Some(Code::F11),
        "f12" => Some(Code::F12),
        "space" => Some(Code::Space),
        "tab" => Some(Code::Tab),
        "enter" | "return" => Some(Code::Enter),
        "esc" | "escape" => Some(Code::Escape),
        "backspace" => Some(Code::Backspace),
        "insert" | "ins" => Some(Code::Insert),
        "delete" | "del" => Some(Code::Delete),
        "home" => Some(Code::Home),
        "end" => Some(Code::End),
        "pageup" | "pgup" => Some(Code::PageUp),
        "pagedown" | "pgdn" => Some(Code::PageDown),
        "`" | "backquote" | "tilde" => Some(Code::Backquote),
        _ => None,
    }
}

/// Manages active global hotkey registrations for the overlay.
///
/// Must be created and kept alive on the thread running the Win32/winit event loop.
pub struct OverlayHotkeys {
    manager: GlobalHotKeyManager,
    registered: Vec<HotKey>,
    id_to_action: HashMap<u32, HotkeyAction>,
    statuses: Vec<HotkeyRegistrationStatus>,
}

impl fmt::Debug for OverlayHotkeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OverlayHotkeys")
            .field("registered_count", &self.registered.len())
            .field("statuses", &self.statuses)
            .finish()
    }
}

impl OverlayHotkeys {
    /// Creates a new global hotkey manager and registers the provided action bindings.
    ///
    /// Individual registration conflicts are captured in [`Self::statuses`] rather than failing
    /// startup so the Troubleshooting panel can report them cleanly.
    pub fn new(bindings: &[(HotkeyAction, String)]) -> Result<Self, PlatformError> {
        let manager = GlobalHotKeyManager::new().map_err(|err| {
            PlatformError::Hotkey(format!("failed to init hotkey manager: {err}"))
        })?;

        let (registered, id_to_action, statuses) = Self::register_bindings(&manager, bindings);

        Ok(Self {
            manager,
            registered,
            id_to_action,
            statuses,
        })
    }

    /// Re-registers all hotkeys in place (must be called on the main Win32/winit thread).
    ///
    /// Note: callers must re-run [`Self::install_handler`] afterwards so the event callback
    /// captures the updated hotkey ID map.
    pub fn rebind(&mut self, bindings: &[(HotkeyAction, String)]) {
        if !self.registered.is_empty()
            && let Err(err) = self.manager.unregister_all(&self.registered)
        {
            warn!(error = %err, "Failed to unregister previous hotkeys during rebind");
        }
        let (registered, id_to_action, statuses) = Self::register_bindings(&self.manager, bindings);
        self.registered = registered;
        self.id_to_action = id_to_action;
        self.statuses = statuses;
    }

    fn register_bindings(
        manager: &GlobalHotKeyManager,
        bindings: &[(HotkeyAction, String)],
    ) -> (
        Vec<HotKey>,
        HashMap<u32, HotkeyAction>,
        Vec<HotkeyRegistrationStatus>,
    ) {
        let mut registered = Vec::new();
        let mut id_to_action = HashMap::new();
        let mut statuses = Vec::with_capacity(bindings.len());

        for (action, spec) in bindings {
            match parse_hotkey(spec) {
                Ok(hk) => match manager.register(hk) {
                    Ok(()) => {
                        info!(?action, binding = %spec, id = hk.id(), "Registered global hotkey");
                        id_to_action.insert(hk.id(), *action);
                        registered.push(hk);
                        statuses.push(HotkeyRegistrationStatus {
                            action: *action,
                            binding: spec.clone(),
                            registered: true,
                            error: None,
                        });
                    }
                    Err(err) => {
                        warn!(?action, binding = %spec, error = %err, "Failed to register global hotkey");
                        statuses.push(HotkeyRegistrationStatus {
                            action: *action,
                            binding: spec.clone(),
                            registered: false,
                            error: Some(err.to_string()),
                        });
                    }
                },
                Err(err) => {
                    warn!(?action, binding = %spec, error = %err, "Invalid hotkey binding");
                    statuses.push(HotkeyRegistrationStatus {
                        action: *action,
                        binding: spec.clone(),
                        registered: false,
                        error: Some(err.to_string()),
                    });
                }
            }
        }

        (registered, id_to_action, statuses)
    }

    /// Returns diagnostic statuses for all configured hotkeys.
    #[must_use]
    pub fn statuses(&self) -> &[HotkeyRegistrationStatus] {
        &self.statuses
    }

    /// Installs a global event handler that translates key-press events into [`HotkeyAction`].
    pub fn install_handler<F>(&self, on_action: F)
    where
        F: Fn(HotkeyAction) + Send + Sync + 'static,
    {
        let map = self.id_to_action.clone();
        GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
            if event.state == HotKeyState::Pressed
                && let Some(&action) = map.get(&event.id)
            {
                on_action(action);
            }
        }));
    }
}

impl Drop for OverlayHotkeys {
    fn drop(&mut self) {
        if !self.registered.is_empty() {
            let _ = self.manager.unregister_all(&self.registered);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_standard_hotkeys() {
        let hk = parse_hotkey("Shift+Space").expect("parse Shift+Space");
        assert_eq!(hk, HotKey::new(Some(Modifiers::SHIFT), Code::Space));

        let hk2 = parse_hotkey("Ctrl+Shift+T").expect("parse Ctrl+Shift+T");
        assert_eq!(
            hk2,
            HotKey::new(Some(Modifiers::CONTROL | Modifiers::SHIFT), Code::KeyT)
        );

        let hk3 = parse_hotkey("alt + f9").expect("parse alt + f9");
        assert_eq!(hk3, HotKey::new(Some(Modifiers::ALT), Code::F9));

        let hk4 = parse_hotkey("F12").expect("parse F12");
        assert_eq!(hk4, HotKey::new(None, Code::F12));
    }

    #[test]
    fn rejects_invalid_hotkeys() {
        assert!(parse_hotkey("").is_err());
        assert!(parse_hotkey("Ctrl+Shift").is_err());
        assert!(parse_hotkey("Ctrl+UnknownKey").is_err());
        assert!(parse_hotkey("A+B").is_err());
    }
}
