use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::Locale;

/// Application-wide user settings persisted locally.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    /// Active PoE 2 trade league name.
    pub league: String,
    /// Preferred interface and client locale.
    pub locale: Locale,
    /// Optional path to the PoE 2 `Client.txt` log file.
    pub client_log_path: Option<PathBuf>,
    /// Global hotkey bindings.
    pub hotkeys: HotkeyConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            league: "Standard".to_owned(),
            locale: Locale::default(),
            client_log_path: None,
            hotkeys: HotkeyConfig::default(),
        }
    }
}

/// Configurable global hotkeys for overlay actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyConfig {
    /// Toggle overlay visibility.
    pub toggle_overlay: String,
    /// Price-check the item under cursor.
    pub price_check: String,
    /// Open the built-in regex generator.
    pub open_regex: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            toggle_overlay: "Shift+Space".to_owned(),
            price_check: "Ctrl+D".to_owned(),
            open_regex: "Ctrl+Shift+F".to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_config_roundtrips_json() {
        let cfg = AppConfig {
            league: "Dawn of the Hunt".to_owned(),
            locale: Locale::Ru,
            client_log_path: Some(PathBuf::from(r"C:\Games\PoE2\logs\Client.txt")),
            hotkeys: HotkeyConfig::default(),
        };

        let json = serde_json::to_string(&cfg).expect("serialize AppConfig");
        let parsed: AppConfig = serde_json::from_str(&json).expect("deserialize AppConfig");
        assert_eq!(parsed, cfg);
    }
}
