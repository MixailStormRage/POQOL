//! System tray icon and menu integration via `tray-icon`.

use std::fmt;

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::PlatformError;

/// Actions triggered from the PoQoL system tray icon or context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    /// Toggle overlay visibility.
    ToggleOverlay,
    /// Toggle click-through (`WS_EX_TRANSPARENT`) mode.
    ToggleClickThrough,
    /// Toggle auto-hiding when Path of Exile 2 is not in foreground.
    ToggleFollowFocus,
    /// Open `%LOCALAPPDATA%\PoQoL` in Windows Explorer.
    OpenConfigDir,
    /// Exit PoQoL cleanly.
    Quit,
}

/// Configuration for initial tray icon labels and checkbox states.
#[derive(Debug, Clone)]
pub struct TrayOptions {
    pub tooltip: String,
    pub toggle_hotkey_label: String,
    pub click_through_hotkey_label: String,
    pub click_through: bool,
    pub follow_game_focus: bool,
}

/// System tray handle that must remain alive on the main event-loop thread.
pub struct OverlayTray {
    _tray_icon: TrayIcon,
    click_through_item: CheckMenuItem,
    follow_focus_item: CheckMenuItem,
    toggle_id: MenuId,
    click_through_id: MenuId,
    follow_focus_id: MenuId,
    open_config_id: MenuId,
    quit_id: MenuId,
}

impl fmt::Debug for OverlayTray {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OverlayTray")
            .field(
                "click_through_checked",
                &self.click_through_item.is_checked(),
            )
            .field("follow_focus_checked", &self.follow_focus_item.is_checked())
            .finish()
    }
}

impl OverlayTray {
    /// Creates the PoQoL system tray icon and context menu on the current UI thread.
    pub fn new(options: &TrayOptions) -> Result<Self, PlatformError> {
        let menu = Menu::new();

        let toggle_item = MenuItem::new(
            format!("Show / Hide Overlay ({})", options.toggle_hotkey_label),
            true,
            None,
        );
        let click_through_item = CheckMenuItem::new(
            format!(
                "Click-Through Mode ({})",
                options.click_through_hotkey_label
            ),
            true,
            options.click_through,
            None,
        );
        let follow_focus_item = CheckMenuItem::new(
            "Auto-hide outside PoE 2",
            true,
            options.follow_game_focus,
            None,
        );
        let open_config_item = MenuItem::new("Open Config Folder", true, None);
        let quit_item = MenuItem::new("Quit PoQoL", true, None);

        let toggle_id = toggle_item.id().clone();
        let click_through_id = click_through_item.id().clone();
        let follow_focus_id = follow_focus_item.id().clone();
        let open_config_id = open_config_item.id().clone();
        let quit_id = quit_item.id().clone();

        menu.append_items(&[
            &toggle_item,
            &click_through_item,
            &follow_focus_item,
            &PredefinedMenuItem::separator(),
            &open_config_item,
            &PredefinedMenuItem::separator(),
            &quit_item,
        ])
        .map_err(|err| PlatformError::Tray(format!("failed to build tray menu: {err}")))?;

        let icon = load_embedded_icon().or_else(|_| build_default_icon())?;
        let tray_icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(&options.tooltip)
            .with_icon(icon)
            .build()
            .map_err(|err| PlatformError::Tray(format!("failed to create tray icon: {err}")))?;

        Ok(Self {
            _tray_icon: tray_icon,
            click_through_item,
            follow_focus_item,
            toggle_id,
            click_through_id,
            follow_focus_id,
            open_config_id,
            quit_id,
        })
    }

    /// Synchronizes the "Click-Through Mode" checkbox in the tray menu.
    pub fn set_click_through_checked(&self, checked: bool) {
        self.click_through_item.set_checked(checked);
    }

    /// Synchronizes the "Auto-hide outside PoE 2" checkbox in the tray menu.
    pub fn set_follow_focus_checked(&self, checked: bool) {
        self.follow_focus_item.set_checked(checked);
    }

    /// Registers event callbacks for tray icon left-clicks and context menu selections.
    pub fn install_handlers<F>(&self, on_action: F)
    where
        F: Fn(TrayAction) + Send + Sync + 'static,
    {
        let on_action = std::sync::Arc::new(on_action);

        let toggle_id = self.toggle_id.clone();
        let click_through_id = self.click_through_id.clone();
        let follow_focus_id = self.follow_focus_id.clone();
        let open_config_id = self.open_config_id.clone();
        let quit_id = self.quit_id.clone();

        let menu_cb = std::sync::Arc::clone(&on_action);
        MenuEvent::set_event_handler(Some(std::sync::Arc::new(move |event: MenuEvent| {
            let id = event.id();
            if *id == toggle_id {
                menu_cb(TrayAction::ToggleOverlay);
            } else if *id == click_through_id {
                menu_cb(TrayAction::ToggleClickThrough);
            } else if *id == follow_focus_id {
                menu_cb(TrayAction::ToggleFollowFocus);
            } else if *id == open_config_id {
                menu_cb(TrayAction::OpenConfigDir);
            } else if *id == quit_id {
                menu_cb(TrayAction::Quit);
            }
        })));

        let icon_cb = on_action;
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                icon_cb(TrayAction::ToggleOverlay);
            }
        }));
    }
}

/// Attempts to load the main executable's embedded Windows icon resource (ID `1`).
fn load_embedded_icon() -> Result<Icon, PlatformError> {
    #[cfg(windows)]
    {
        Icon::from_resource(1, Some((32, 32)))
            .map_err(|err| PlatformError::Tray(format!("failed to load embedded exe icon: {err}")))
    }
    #[cfg(not(windows))]
    {
        Err(PlatformError::UnsupportedPlatform)
    }
}

/// Generates a crisp 32x32 RGBA PoQoL emblem (dark obsidian circle with a golden PoE diamond).
fn build_default_icon() -> Result<Icon, PlatformError> {
    const SIZE: u32 = 32;
    let mut rgba = vec![0u8; (SIZE * SIZE * 4) as usize];
    let center = (SIZE as f32 - 1.0) / 2.0;

    for y in 0..SIZE {
        for x in 0..SIZE {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let manhattan = dx.abs() + dy.abs();

            let pixel = if manhattan <= 6.2 {
                // Warm PoE gold core diamond (#DFCF99)
                [0xDF, 0xCF, 0x99, 0xFF]
            } else if manhattan <= 8.5 {
                // Deep bronze diamond rim (#8F6E39)
                [0x8F, 0x6E, 0x39, 0xFF]
            } else if dist <= 13.0 {
                // Dark obsidian background (#181512)
                [0x18, 0x15, 0x12, 0xFF]
            } else if dist <= 15.0 {
                // Outer antique gold ring (#B89B5E)
                [0xB8, 0x9B, 0x5E, 0xFF]
            } else {
                // Transparent corner
                [0x00, 0x00, 0x00, 0x00]
            };

            let idx = ((y * SIZE + x) * 4) as usize;
            rgba[idx..idx + 4].copy_from_slice(&pixel);
        }
    }

    Icon::from_rgba(rgba, SIZE, SIZE)
        .map_err(|err| PlatformError::Tray(format!("failed to construct tray icon RGBA: {err}")))
}
