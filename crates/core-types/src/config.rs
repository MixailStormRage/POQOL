use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::{Locale, PriceCurrencyFilter};

/// Overlay color theme presets selectable in Settings.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum UiTheme {
    #[default]
    ObsidianGold,
    MidnightSlate,
    CrimsonVaal,
}

impl UiTheme {
    /// Converts a zero-based UI selector index into [`UiTheme`].
    #[must_use]
    pub const fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::MidnightSlate,
            2 => Self::CrimsonVaal,
            _ => Self::ObsidianGold,
        }
    }

    /// Converts this theme into its zero-based UI index.
    #[must_use]
    pub const fn to_index(self) -> i32 {
        match self {
            Self::ObsidianGold => 0,
            Self::MidnightSlate => 1,
            Self::CrimsonVaal => 2,
        }
    }

    /// Human-readable theme name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ObsidianGold => "Obsidian Gold",
            Self::MidnightSlate => "Midnight Slate",
            Self::CrimsonVaal => "Crimson Vaal",
        }
    }
}

const fn default_true() -> bool {
    true
}

/// Application-wide user settings persisted locally in `%LOCALAPPDATA%\PoQoL\config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Active PoE 2 trade league name.
    pub league: String,
    /// Preferred interface and client locale.
    pub locale: Locale,
    /// Visual theme preset for the overlay UI.
    pub theme: UiTheme,
    /// Check GitHub Releases automatically on startup.
    #[serde(default = "default_true")]
    pub check_updates_on_startup: bool,
    /// Automatically query Trade2 API when inspecting non-currency items via Ctrl+D.
    #[serde(default = "default_true")]
    pub auto_search_trade: bool,
    /// Preferred buyout price currency equivalent filter for Trade2 queries.
    #[serde(default)]
    pub price_currency: PriceCurrencyFilter,
    /// Optional path to the PoE 2 `Client.txt` log file.
    pub client_log_path: Option<PathBuf>,
    /// Overlay window behavior settings.
    pub overlay: OverlayConfig,
    /// Global hotkey bindings.
    pub hotkeys: HotkeyConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            league: "Standard".to_owned(),
            locale: Locale::default(),
            theme: UiTheme::default(),
            check_updates_on_startup: true,
            auto_search_trade: true,
            price_currency: PriceCurrencyFilter::default(),
            client_log_path: None,
            overlay: OverlayConfig::default(),
            hotkeys: HotkeyConfig::default(),
        }
    }
}

/// Overlay window behavior and focus-gate settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OverlayConfig {
    /// Automatically hide the overlay when Path of Exile 2 loses focus to another app.
    pub follow_game_focus: bool,
    /// Start the overlay in click-through (`WS_EX_TRANSPARENT`) mode.
    pub click_through_on_start: bool,
    /// Show the overlay window immediately on startup.
    pub show_on_startup: bool,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            follow_game_focus: true,
            click_through_on_start: false,
            show_on_startup: true,
        }
    }
}

/// Configurable global hotkeys for overlay actions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    /// Toggle overlay visibility.
    pub toggle_overlay: String,
    /// Toggle click-through (`WS_EX_TRANSPARENT`) mode.
    pub toggle_click_through: String,
    /// Price-check the item under cursor.
    pub price_check: String,
    /// Open the built-in regex generator.
    pub open_regex: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            toggle_overlay: "Shift+Space".to_owned(),
            toggle_click_through: "Ctrl+Shift+T".to_owned(),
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
            theme: UiTheme::MidnightSlate,
            check_updates_on_startup: false,
            auto_search_trade: false,
            price_currency: PriceCurrencyFilter::Divine,
            client_log_path: Some(PathBuf::from(r"C:\Games\PoE2\logs\Client.txt")),
            overlay: OverlayConfig {
                follow_game_focus: false,
                click_through_on_start: true,
                show_on_startup: true,
            },
            hotkeys: HotkeyConfig::default(),
        };

        let json = serde_json::to_string(&cfg).expect("serialize AppConfig");
        let parsed: AppConfig = serde_json::from_str(&json).expect("deserialize AppConfig");
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn partial_config_uses_defaults() {
        let parsed: AppConfig =
            serde_json::from_str(r#"{"league":"Rise of the Abyssal"}"#).expect("parse partial");
        assert_eq!(parsed.league, "Rise of the Abyssal");
        assert_eq!(parsed.locale, Locale::En);
        assert!(parsed.check_updates_on_startup);
        assert!(parsed.auto_search_trade);
        assert_eq!(
            parsed.price_currency,
            PriceCurrencyFilter::ExaltedEquivalent
        );
        assert!(parsed.overlay.follow_game_focus);
        assert_eq!(parsed.hotkeys.toggle_overlay, "Shift+Space");
        assert_eq!(parsed.hotkeys.toggle_click_through, "Ctrl+Shift+T");
    }
}
