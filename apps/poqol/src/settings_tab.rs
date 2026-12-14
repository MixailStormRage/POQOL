//! Controller state and Slint snapshot for Tab 5 ("Settings" — league, locale, themes, hotkeys,
//! `Client.txt` path, and GitHub Releases updater).

use std::path::PathBuf;

use core_types::{AppConfig, HotkeyConfig, Locale, UiTheme};
use win_platform::hotkey::parse_hotkey;

use crate::AppWindow;
use crate::updater::{CURRENT_RELEASE_TAG, UpdateCheckOutcome};

/// Owned UI snapshot applied safely onto [`AppWindow`] for Tab 5 & root theme/locale state.
#[derive(Debug, Clone)]
pub struct SettingsUiSnapshot {
    ui_theme: i32,
    locale_ru: bool,
    follow_game_focus: bool,
    click_through_on_start: bool,
    show_on_startup: bool,
    check_updates_on_startup: bool,
    auto_search_trade: bool,
    current_version: String,
    update_status: String,
    update_has_download: bool,
    update_busy: bool,
    status_text: String,
    inputs: Option<SettingsInputFields>,
}

#[derive(Debug, Clone)]
struct SettingsInputFields {
    league: String,
    client_log_path: String,
    hotkey_toggle: String,
    hotkey_clickthrough: String,
    hotkey_pricecheck: String,
    hotkey_regex: String,
}

impl SettingsUiSnapshot {
    /// Applies settings fields onto `win` on the Slint UI thread.
    pub fn apply_to(self, win: &AppWindow) {
        win.set_ui_theme(self.ui_theme);
        win.set_settings_locale_ru(self.locale_ru);
        win.set_settings_follow_focus(self.follow_game_focus);
        win.set_settings_clickthrough_start(self.click_through_on_start);
        win.set_settings_show_startup(self.show_on_startup);
        win.set_settings_auto_update(self.check_updates_on_startup);
        win.set_settings_auto_search(self.auto_search_trade);
        win.set_settings_version_text(self.current_version.into());
        win.set_settings_update_status_text(self.update_status.into());
        win.set_settings_update_has_download(self.update_has_download);
        win.set_settings_update_busy(self.update_busy);
        win.set_settings_status_text(self.status_text.into());

        if let Some(fields) = self.inputs {
            win.set_settings_league_text(fields.league.into());
            win.set_settings_client_log_text(fields.client_log_path.into());
            win.set_settings_hk_toggle_text(fields.hotkey_toggle.into());
            win.set_settings_hk_clickthrough_text(fields.hotkey_clickthrough.into());
            win.set_settings_hk_pricecheck_text(fields.hotkey_pricecheck.into());
            win.set_settings_hk_regex_text(fields.hotkey_regex.into());
        }
    }
}

/// Manages editable overlay settings, validation, and GitHub release updater state.
#[derive(Debug)]
pub struct SettingsTabState {
    pub league: String,
    pub locale: Locale,
    pub theme: UiTheme,
    pub client_log_path: String,
    pub hk_toggle: String,
    pub hk_clickthrough: String,
    pub hk_pricecheck: String,
    pub hk_regex: String,
    pub follow_game_focus: bool,
    pub click_through_on_start: bool,
    pub show_on_startup: bool,
    pub check_updates_on_startup: bool,
    pub auto_search_trade: bool,
    pub update_status: String,
    pub update_busy: bool,
    pub download_url: Option<String>,
    pub download_asset_name: Option<String>,
    pub release_url: String,
    pub status_text: String,
}

impl SettingsTabState {
    /// Initializes draft fields from persisted [`AppConfig`] and detected `Client.txt` path.
    #[must_use]
    pub fn from_config(cfg: &AppConfig, detected_log: Option<PathBuf>) -> Self {
        let log_str = cfg
            .client_log_path
            .as_ref()
            .or(detected_log.as_ref())
            .map(|p| p.display().to_string())
            .unwrap_or_default();

        Self {
            league: cfg.league.clone(),
            locale: cfg.locale,
            theme: cfg.theme,
            client_log_path: log_str,
            hk_toggle: cfg.hotkeys.toggle_overlay.clone(),
            hk_clickthrough: cfg.hotkeys.toggle_click_through.clone(),
            hk_pricecheck: cfg.hotkeys.price_check.clone(),
            hk_regex: cfg.hotkeys.open_regex.clone(),
            follow_game_focus: cfg.overlay.follow_game_focus,
            click_through_on_start: cfg.overlay.click_through_on_start,
            show_on_startup: cfg.overlay.show_on_startup,
            check_updates_on_startup: cfg.check_updates_on_startup,
            auto_search_trade: cfg.auto_search_trade,
            update_status: format!("Version: {CURRENT_RELEASE_TAG}"),
            update_busy: false,
            download_url: None,
            download_asset_name: None,
            release_url: crate::updater::RELEASES_PAGE_URL.to_owned(),
            status_text: String::new(),
        }
    }

    pub fn sync_from_config(&mut self, cfg: &AppConfig) {
        self.league = cfg.league.clone();
        self.locale = cfg.locale;
        self.theme = cfg.theme;
        self.follow_game_focus = cfg.overlay.follow_game_focus;
        self.click_through_on_start = cfg.overlay.click_through_on_start;
        self.show_on_startup = cfg.overlay.show_on_startup;
        self.check_updates_on_startup = cfg.check_updates_on_startup;
        self.auto_search_trade = cfg.auto_search_trade;
        if let Some(ref p) = cfg.client_log_path {
            self.client_log_path = p.display().to_string();
        }
    }

    pub fn apply_update_outcome(&mut self, outcome: UpdateCheckOutcome) {
        self.update_busy = false;
        self.update_status = outcome.summary;
        self.release_url = outcome.release_url;
        if outcome.has_update {
            self.download_url = outcome.asset_url;
            self.download_asset_name = outcome.asset_name;
        } else {
            self.download_url = None;
            self.download_asset_name = None;
        }
    }

    /// Validates draft hotkeys & produces an updated [`AppConfig`] ready to save & apply live.
    pub fn build_validated_config(&self, base: &AppConfig) -> Result<AppConfig, String> {
        for (label, spec) in [
            ("Toggle Overlay", self.hk_toggle.as_str()),
            ("Click-Through", self.hk_clickthrough.as_str()),
            ("Price Check", self.hk_pricecheck.as_str()),
            ("Open Regex", self.hk_regex.as_str()),
        ] {
            parse_hotkey(spec).map_err(|err| format!("{label} hotkey error: {err}"))?;
        }

        let trimmed_league = self.league.trim();
        let league = if trimmed_league.is_empty() {
            "Standard".to_owned()
        } else {
            trimmed_league.to_owned()
        };

        let trimmed_log = self.client_log_path.trim();
        let client_log_path = (!trimmed_log.is_empty()).then(|| PathBuf::from(trimmed_log));

        let mut next = base.clone();
        next.league = league;
        next.locale = self.locale;
        next.theme = self.theme;
        next.check_updates_on_startup = self.check_updates_on_startup;
        next.auto_search_trade = self.auto_search_trade;
        next.client_log_path = client_log_path;
        next.overlay.follow_game_focus = self.follow_game_focus;
        next.overlay.click_through_on_start = self.click_through_on_start;
        next.overlay.show_on_startup = self.show_on_startup;
        next.hotkeys = HotkeyConfig {
            toggle_overlay: self.hk_toggle.trim().to_owned(),
            toggle_click_through: self.hk_clickthrough.trim().to_owned(),
            price_check: self.hk_pricecheck.trim().to_owned(),
            open_regex: self.hk_regex.trim().to_owned(),
        };
        Ok(next)
    }

    /// Creates a UI snapshot; pass `update_inputs = false` while typing in text fields.
    #[must_use]
    pub fn snapshot(&self, update_inputs: bool) -> SettingsUiSnapshot {
        SettingsUiSnapshot {
            ui_theme: self.theme.to_index(),
            locale_ru: self.locale == Locale::Ru,
            follow_game_focus: self.follow_game_focus,
            click_through_on_start: self.click_through_on_start,
            show_on_startup: self.show_on_startup,
            check_updates_on_startup: self.check_updates_on_startup,
            auto_search_trade: self.auto_search_trade,
            current_version: CURRENT_RELEASE_TAG.to_owned(),
            update_status: self.update_status.clone(),
            update_has_download: self.download_url.is_some() && self.download_asset_name.is_some(),
            update_busy: self.update_busy,
            status_text: self.status_text.clone(),
            inputs: update_inputs.then(|| SettingsInputFields {
                league: self.league.clone(),
                client_log_path: self.client_log_path.clone(),
                hotkey_toggle: self.hk_toggle.clone(),
                hotkey_clickthrough: self.hk_clickthrough.clone(),
                hotkey_pricecheck: self.hk_pricecheck.clone(),
                hotkey_regex: self.hk_regex.clone(),
            }),
        }
    }

    pub fn apply_to(&self, win: &AppWindow, update_inputs: bool) {
        self.snapshot(update_inputs).apply_to(win);
    }
}
