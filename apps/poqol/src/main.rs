#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod inspector;
mod logging;

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::Duration;

use anyhow::Context;
use core_types::AppConfig;
use inspector::InspectorView;
use item_parser::parse_item;
use raw_window_handle::HasWindowHandle;
use slint::winit_030::{WinitWindowAccessor, winit};
use slint::{CloseRequestResponse, ComponentHandle, Weak};
use tokio::sync::mpsc;
use tracing::{error, info, warn};
use win_platform::Hwnd;
use win_platform::clipboard::{ClipboardCaptureConfig, capture_item_text, read_clipboard_text};
use win_platform::elevation::{ElevationReport, inspect_elevation};
use win_platform::game_window::{FocusGateReport, FocusGateState, evaluate_focus_gate};
use win_platform::hotkey::{HotkeyAction, HotkeyRegistrationStatus, OverlayHotkeys};
use win_platform::overlay::{
    OverlayStyleOptions, OverlayStyleSnapshot, apply_overlay_styles, install_overlay_subclass,
    read_overlay_style_flags, remove_overlay_subclass, set_click_through,
};
use win_platform::tray::{OverlayTray, TrayAction, TrayOptions};
use winit::window::WindowLevel;

#[cfg(target_os = "windows")]
use winit::platform::windows::WindowAttributesExtWindows;

mod ui {
    #![allow(clippy::all, clippy::todo, missing_debug_implementations)]
    slint::include_modules!();
}

use ui::AppWindow;

thread_local! {
    static MAIN_TRAY: RefCell<Option<OverlayTray>> = const { RefCell::new(None) };
}

#[derive(Debug)]
enum AppCommand {
    ToggleOverlay,
    HideOverlay,
    ToggleClickThrough,
    ToggleFollowFocus,
    CaptureItem,
    ParseClipboard,
    OpenConfigDir,
    RefreshDiagnostics,
    Quit,
}

#[derive(Debug)]
struct SharedOverlayHandle {
    hwnd: AtomicIsize,
    subclass_installed: AtomicBool,
}

impl SharedOverlayHandle {
    const fn new() -> Self {
        Self {
            hwnd: AtomicIsize::new(0),
            subclass_installed: AtomicBool::new(false),
        }
    }

    fn get(&self) -> Option<Hwnd> {
        Hwnd::new(self.hwnd.load(Ordering::Relaxed))
    }

    fn set(&self, hwnd: Hwnd) {
        self.hwnd.store(hwnd.as_raw(), Ordering::Relaxed);
    }

    fn mark_subclass_installed(&self) -> bool {
        !self.subclass_installed.swap(true, Ordering::SeqCst)
    }
}

#[derive(Debug)]
struct OrchestratorState {
    config: AppConfig,
    config_path: PathBuf,
    user_visible: bool,
    actually_visible: bool,
    suppressed_by_focus: bool,
    click_through: bool,
    last_focus_state: Option<FocusGateState>,
    capturing: Arc<AtomicBool>,
}

fn configure_slint_backend() -> anyhow::Result<()> {
    slint::BackendSelector::new()
        .backend_name("winit".into())
        .with_winit_window_attributes_hook(|attrs| {
            let attrs = attrs
                .with_transparent(true)
                .with_decorations(false)
                .with_window_level(WindowLevel::AlwaysOnTop)
                .with_active(false);

            #[cfg(target_os = "windows")]
            let attrs = attrs.with_skip_taskbar(true);

            attrs
        })
        .select()
        .context("failed to select Slint winit backend")
}

fn ensure_win32_overlay_setup(
    winit_window: &winit::window::Window,
    shared_handle: &SharedOverlayHandle,
    click_through: bool,
) {
    let raw_handle = match winit_window.window_handle() {
        Ok(handle) => handle.as_raw(),
        Err(err) => {
            warn!(error = %err, "failed to read raw window handle from winit window");
            return;
        }
    };

    let hwnd = match Hwnd::from_raw_window_handle(raw_handle) {
        Ok(hwnd) => hwnd,
        Err(err) => {
            warn!(error = %err, "failed to extract Win32 HWND");
            return;
        }
    };

    shared_handle.set(hwnd);

    if shared_handle.mark_subclass_installed()
        && let Err(err) = install_overlay_subclass(hwnd)
    {
        warn!(error = %err, "failed to install overlay Win32 subclass");
    }

    if let Err(err) = winit_window.set_cursor_hittest(!click_through) {
        warn!(error = %err, click_through, "winit set_cursor_hittest failed");
    }

    let opts = OverlayStyleOptions {
        no_activate: true,
        topmost: true,
        tool_window: true,
        click_through,
    };
    if let Err(err) = apply_overlay_styles(hwnd, opts) {
        warn!(error = %err, "failed to apply Win32 overlay styles");
    }
}

fn apply_click_through_on_ui(
    window: &AppWindow,
    shared_handle: &SharedOverlayHandle,
    click_through: bool,
) {
    window.set_click_through(click_through);
    let _ = window.window().with_winit_window(|winit_window| {
        if let Err(err) = winit_window.set_cursor_hittest(!click_through) {
            warn!(error = %err, click_through, "winit set_cursor_hittest failed");
        }
        ensure_win32_overlay_setup(winit_window, shared_handle, click_through);
    });

    if let Some(hwnd) = shared_handle.get()
        && let Err(err) = set_click_through(hwnd, click_through)
    {
        warn!(error = %err, click_through, "Win32 set_click_through failed");
    }

    MAIN_TRAY.with(|slot| {
        if let Some(tray) = slot.borrow().as_ref() {
            tray.set_click_through_checked(click_through);
        }
    });
}

fn set_window_visibility_on_ui(
    window: &AppWindow,
    shared_handle: &SharedOverlayHandle,
    visible: bool,
    click_through: bool,
) {
    if visible {
        if let Err(err) = window.show() {
            error!(error = %err, "failed to show overlay window");
            return;
        }
        let _ = window.window().with_winit_window(|winit_window| {
            ensure_win32_overlay_setup(winit_window, shared_handle, click_through);
        });
    } else if let Err(err) = window.hide() {
        error!(error = %err, "failed to hide overlay window");
    }
}

fn push_diagnostics_to_ui(
    weak_window: &Weak<AppWindow>,
    focus: FocusGateReport,
    elevation: ElevationReport,
    hwnd: Option<Hwnd>,
    style_flags: Option<OverlayStyleSnapshot>,
) {
    let weak = weak_window.clone();
    let _ = slint::invoke_from_event_loop(move || {
        let Some(win) = weak.upgrade() else {
            return;
        };

        let (badge, focused) = match focus.state {
            FocusGateState::GameForeground => ("Focused", true),
            FocusGateState::OverlayForeground => ("Overlay Focused", true),
            FocusGateState::OtherAppForeground => ("Unfocused", false),
            FocusGateState::FailOpen => ("Fail-Open", true),
            FocusGateState::GameNotRunning => ("Not Detected", false),
        };

        let process_text = if let Some(ref gw) = focus.game_window {
            format!("{} (PID {}) • {}", gw.process_name, gw.pid, gw.source)
        } else if let Some(pid) = focus.game_pid {
            let name = focus.game_process_name.as_deref().unwrap_or("PathOfExile*");
            format!("{name} (PID {pid}) • window minimized/hidden")
        } else {
            "Waiting for PathOfExile* process...".to_owned()
        };

        let bounds_text = if let Some(ref gw) = focus.game_window {
            format!(
                "{}×{} @ ({}, {})",
                gw.client_bounds.width,
                gw.client_bounds.height,
                gw.client_bounds.x,
                gw.client_bounds.y
            )
        } else {
            "—".to_owned()
        };

        let fg_text = match focus.foreground.pid {
            Some(pid) if !focus.foreground.title.is_empty() => format!(
                "{} (PID {}) — {}",
                focus.foreground.process_name, pid, focus.foreground.title
            ),
            Some(pid) => format!("{} (PID {})", focus.foreground.process_name, pid),
            None => focus.foreground.process_name.clone(),
        };

        win.set_game_running(focus.game_running);
        win.set_game_focused(focused);
        win.set_game_status_badge(badge.into());
        win.set_game_process_text(process_text.into());
        win.set_game_bounds_text(bounds_text.into());
        win.set_foreground_text(fg_text.into());

        win.set_uipi_warning(elevation.uipi_mismatch);
        win.set_elevation_text(elevation.detail.into());

        if let Some(hwnd) = hwnd {
            win.set_hwnd_text(format!("0x{:08X}", hwnd.as_raw() as usize).into());
        }

        if let Some(flags) = style_flags {
            win.set_flag_noactivate(flags.no_activate);
            win.set_flag_topmost(flags.topmost);
            win.set_flag_layered(flags.layered);
            win.set_flag_transparent(flags.transparent);
        }
    });
}

fn push_inspector_error(weak_window: &Weak<AppWindow>, message: String) {
    let weak = weak_window.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = weak.upgrade() {
            win.set_capture_has_error(true);
            win.set_capture_status_text(message.into());
            win.set_active_tab(1);
        }
    });
}

fn push_parsed_item_to_ui(
    weak_window: &Weak<AppWindow>,
    shared_handle: &Arc<SharedOverlayHandle>,
    view: InspectorView,
    ensure_visible: bool,
    click_through: bool,
) {
    let weak = weak_window.clone();
    let handle = Arc::clone(shared_handle);
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = weak.upgrade() {
            view.apply_to(&win);
            if ensure_visible {
                set_window_visibility_on_ui(&win, &handle, true, click_through);
            }
        }
    });
}

fn format_hotkey_status(
    statuses: &[HotkeyRegistrationStatus],
    action: HotkeyAction,
    fallback: &str,
) -> (String, bool) {
    if let Some(st) = statuses.iter().find(|s| s.action == action) {
        if st.registered {
            (format!("{} • OK", st.binding), true)
        } else {
            (format!("{} • Conflict", st.binding), false)
        }
    } else {
        (format!("{fallback} • Inactive"), false)
    }
}

async fn run_orchestrator(
    mut rx: mpsc::UnboundedReceiver<AppCommand>,
    weak_window: Weak<AppWindow>,
    shared_handle: Arc<SharedOverlayHandle>,
    mut state: OrchestratorState,
) {
    let mut poll = tokio::time::interval_at(
        tokio::time::Instant::now() + Duration::from_millis(250),
        Duration::from_millis(250),
    );
    poll.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            Some(cmd) = rx.recv() => {
                match cmd {
                    AppCommand::ToggleOverlay => {
                        state.user_visible = !state.user_visible;
                        state.suppressed_by_focus = false;
                        state.actually_visible = state.user_visible;

                        let weak = weak_window.clone();
                        let handle = Arc::clone(&shared_handle);
                        let visible = state.actually_visible;
                        let click_through = state.click_through;
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(win) = weak.upgrade() {
                                set_window_visibility_on_ui(&win, &handle, visible, click_through);
                            }
                        });
                        info!(visible, "Overlay visibility toggled");
                    }
                    AppCommand::HideOverlay => {
                        state.user_visible = false;
                        state.suppressed_by_focus = false;
                        state.actually_visible = false;

                        let weak = weak_window.clone();
                        let handle = Arc::clone(&shared_handle);
                        let click_through = state.click_through;
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(win) = weak.upgrade() {
                                set_window_visibility_on_ui(&win, &handle, false, click_through);
                            }
                        });
                    }
                    AppCommand::ToggleClickThrough => {
                        state.click_through = !state.click_through;
                        let weak = weak_window.clone();
                        let handle = Arc::clone(&shared_handle);
                        let click_through = state.click_through;
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(win) = weak.upgrade() {
                                apply_click_through_on_ui(&win, &handle, click_through);
                            }
                        });
                        info!(click_through, "Click-through mode toggled");
                    }
                    AppCommand::ToggleFollowFocus => {
                        state.config.overlay.follow_game_focus = !state.config.overlay.follow_game_focus;
                        let enabled = state.config.overlay.follow_game_focus;
                        if let Err(err) = config::save_at(&state.config_path, &state.config) {
                            warn!(error = %err, "failed to persist follow_game_focus in config.toml");
                        }

                        if !enabled && state.suppressed_by_focus && state.user_visible {
                            state.suppressed_by_focus = false;
                            state.actually_visible = true;
                            let weak = weak_window.clone();
                            let handle = Arc::clone(&shared_handle);
                            let click_through = state.click_through;
                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(win) = weak.upgrade() {
                                    set_window_visibility_on_ui(&win, &handle, true, click_through);
                                }
                            });
                        }

                        let weak = weak_window.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(win) = weak.upgrade() {
                                win.set_follow_game_focus(enabled);
                            }
                            MAIN_TRAY.with(|slot| {
                                if let Some(tray) = slot.borrow().as_ref() {
                                    tray.set_follow_focus_checked(enabled);
                                }
                            });
                        });
                        info!(follow_game_focus = enabled, "Updated auto-hide outside PoE 2 setting");
                    }
                    AppCommand::CaptureItem => {
                        if state.capturing.swap(true, Ordering::SeqCst) {
                            continue;
                        }
                        let focus = evaluate_focus_gate();
                        let in_game = focus.game_running && focus.state.allows_overlay();
                        let capturing_flag = Arc::clone(&state.capturing);
                        let weak = weak_window.clone();
                        let handle = Arc::clone(&shared_handle);
                        let click_through = state.click_through;

                        state.user_visible = true;
                        state.suppressed_by_focus = false;
                        state.actually_visible = true;

                        tokio::spawn(async move {
                            let res = tokio::task::spawn_blocking(
                                move || -> Result<(String, String), win_platform::PlatformError> {
                                    if in_game {
                                        let outcome =
                                            capture_item_text(&ClipboardCaptureConfig::default())?;
                                        let method = if outcome.used_advanced_copy {
                                            "Ctrl+Alt+C"
                                        } else {
                                            "Ctrl+C fallback"
                                        };
                                        Ok((
                                            outcome.text,
                                            format!(
                                                "Captured via {method} in {} ms",
                                                outcome.elapsed_ms
                                            ),
                                        ))
                                    } else {
                                        let text = read_clipboard_text()?;
                                        Ok((
                                            text,
                                            "Parsed directly from clipboard (PoE 2 not focused)"
                                                .to_owned(),
                                        ))
                                    }
                                },
                            )
                            .await;

                            capturing_flag.store(false, Ordering::SeqCst);

                            match res {
                                Ok(Ok((raw, source_label))) => match parse_item(&raw) {
                                    Ok(item) => {
                                        info!(
                                            base_type = %item.base_type,
                                            rarity = ?item.rarity,
                                            category = ?item.category,
                                            mods = item.mods.len(),
                                            advanced = item.has_advanced_mod_desc,
                                            "Parsed PoE 2 item"
                                        );
                                        let status = format!(
                                            "{source_label} • {} • {} mods",
                                            item.locale.code().to_uppercase(),
                                            item.mods.len()
                                        );
                                        let view = InspectorView::from_item(&item, status);
                                        push_parsed_item_to_ui(&weak, &handle, view, true, click_through);
                                    }
                                    Err(err) => {
                                        warn!(error = %err, "Failed to parse captured item text");
                                        push_inspector_error(&weak, format!("Parse error: {err}"));
                                    }
                                },
                                Ok(Err(err)) => {
                                    warn!(error = %err, "Item clipboard capture failed");
                                    push_inspector_error(&weak, format!("Capture failed: {err}"));
                                }
                                Err(err) => {
                                    error!(error = %err, "Clipboard capture worker panicked");
                                }
                            }
                        });
                    }
                    AppCommand::ParseClipboard => {
                        let weak = weak_window.clone();
                        let handle = Arc::clone(&shared_handle);
                        let click_through = state.click_through;
                        tokio::spawn(async move {
                            let read = tokio::task::spawn_blocking(read_clipboard_text).await;
                            match read {
                                Ok(Ok(raw)) => match parse_item(&raw) {
                                    Ok(item) => {
                                        let status = format!(
                                            "Parsed from clipboard • {} • {} mods",
                                            item.locale.code().to_uppercase(),
                                            item.mods.len()
                                        );
                                        let view = InspectorView::from_item(&item, status);
                                        push_parsed_item_to_ui(&weak, &handle, view, false, click_through);
                                    }
                                    Err(err) => {
                                        push_inspector_error(&weak, format!("Clipboard is not a PoE 2 item: {err}"));
                                    }
                                },
                                Ok(Err(err)) => {
                                    push_inspector_error(&weak, format!("Clipboard read error: {err}"));
                                }
                                Err(err) => {
                                    error!(error = %err, "Clipboard read worker panicked");
                                }
                            }
                        });
                    }
                    AppCommand::OpenConfigDir => {
                        if let Err(err) = config::open_config_dir(&state.config_path) {
                            warn!(error = %err, "failed to open config directory");
                        }
                    }
                    AppCommand::RefreshDiagnostics => {
                        let focus = evaluate_focus_gate();
                        let elevation = inspect_elevation(focus.game_pid);
                        let hwnd = shared_handle.get();
                        let flags = hwnd.and_then(|h| read_overlay_style_flags(h).ok());
                        push_diagnostics_to_ui(&weak_window, focus, elevation, hwnd, flags);
                    }
                    AppCommand::Quit => {
                        info!("Quit requested; shutting down PoQoL");
                        let _ = slint::invoke_from_event_loop(|| {
                            let _ = slint::quit_event_loop();
                        });
                        break;
                    }
                }
            }
            _ = poll.tick() => {
                let focus = evaluate_focus_gate();
                let elevation = inspect_elevation(focus.game_pid);
                let hwnd = shared_handle.get();
                let flags = hwnd.and_then(|h| read_overlay_style_flags(h).ok());

                // React to foreground transitions when Path of Exile 2 is running so manual
                // tray/hotkey toggles are respected until the user switches focus.
                if state.config.overlay.follow_game_focus && focus.game_running {
                    let prev_state = state.last_focus_state;
                    if focus.state == FocusGateState::OtherAppForeground
                        && prev_state != Some(FocusGateState::OtherAppForeground)
                        && state.actually_visible
                    {
                        state.suppressed_by_focus = true;
                        state.actually_visible = false;
                        let weak = weak_window.clone();
                        let handle = Arc::clone(&shared_handle);
                        let click_through = state.click_through;
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(win) = weak.upgrade() {
                                set_window_visibility_on_ui(&win, &handle, false, click_through);
                            }
                        });
                    } else if focus.state.allows_overlay()
                        && state.suppressed_by_focus
                        && state.user_visible
                    {
                        state.suppressed_by_focus = false;
                        state.actually_visible = true;
                        let weak = weak_window.clone();
                        let handle = Arc::clone(&shared_handle);
                        let click_through = state.click_through;
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(win) = weak.upgrade() {
                                set_window_visibility_on_ui(&win, &handle, true, click_through);
                            }
                        });
                    }
                } else if !focus.game_running && state.suppressed_by_focus && state.user_visible {
                    state.suppressed_by_focus = false;
                }

                state.last_focus_state = Some(focus.state);
                push_diagnostics_to_ui(&weak_window, focus, elevation, hwnd, flags);
            }
        }
    }
}

fn main() -> anyhow::Result<()> {
    let log_path = config::default_log_path();
    logging::init_tracing(&log_path);

    let loaded = config::load_or_create();
    info!(
        version = env!("CARGO_PKG_VERSION"),
        league = %loaded.config.league,
        locale = loaded.config.locale.code(),
        config_path = %loaded.path.display(),
        created_default = loaded.created_default,
        log_path = %log_path.display(),
        "Starting Path of Quality of Life (PoQoL)"
    );

    configure_slint_backend()?;

    let window = AppWindow::new().context("failed to initialize Slint AppWindow")?;
    let shared_handle = Arc::new(SharedOverlayHandle::new());

    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel::<AppCommand>();

    // Register global hotkeys on the main Win32 event-loop thread.
    let hotkey_bindings = vec![
        (
            HotkeyAction::ToggleOverlay,
            loaded.config.hotkeys.toggle_overlay.clone(),
        ),
        (
            HotkeyAction::ToggleClickThrough,
            loaded.config.hotkeys.toggle_click_through.clone(),
        ),
        (
            HotkeyAction::PriceCheck,
            loaded.config.hotkeys.price_check.clone(),
        ),
    ];

    let hotkeys = match OverlayHotkeys::new(&hotkey_bindings) {
        Ok(hk) => {
            let tx = cmd_tx.clone();
            hk.install_handler(move |action| {
                let cmd = match action {
                    HotkeyAction::ToggleOverlay => AppCommand::ToggleOverlay,
                    HotkeyAction::ToggleClickThrough => AppCommand::ToggleClickThrough,
                    HotkeyAction::PriceCheck => AppCommand::CaptureItem,
                };
                let _ = tx.send(cmd);
            });
            Some(hk)
        }
        Err(err) => {
            warn!(error = %err, "Failed to initialize global hotkey manager");
            None
        }
    };

    // Create system tray icon on the main Win32 event-loop thread.
    let tray_options = TrayOptions {
        tooltip: format!("PoQoL v{} — PoE 2 Overlay", env!("CARGO_PKG_VERSION")),
        toggle_hotkey_label: loaded.config.hotkeys.toggle_overlay.clone(),
        click_through_hotkey_label: loaded.config.hotkeys.toggle_click_through.clone(),
        click_through: loaded.config.overlay.click_through_on_start,
        follow_game_focus: loaded.config.overlay.follow_game_focus,
    };
    match OverlayTray::new(&tray_options) {
        Ok(tray) => {
            let tx = cmd_tx.clone();
            tray.install_handlers(move |action| {
                let cmd = match action {
                    TrayAction::ToggleOverlay => AppCommand::ToggleOverlay,
                    TrayAction::ToggleClickThrough => AppCommand::ToggleClickThrough,
                    TrayAction::ToggleFollowFocus => AppCommand::ToggleFollowFocus,
                    TrayAction::OpenConfigDir => AppCommand::OpenConfigDir,
                    TrayAction::Quit => AppCommand::Quit,
                };
                let _ = tx.send(cmd);
            });
            MAIN_TRAY.with(|slot| {
                *slot.borrow_mut() = Some(tray);
            });
        }
        Err(err) => {
            warn!(error = %err, "Failed to create system tray icon");
        }
    }

    // Initialize UI properties.
    let statuses = hotkeys
        .as_ref()
        .map(OverlayHotkeys::statuses)
        .unwrap_or(&[]);
    let (toggle_hk_text, toggle_hk_ok) = format_hotkey_status(
        statuses,
        HotkeyAction::ToggleOverlay,
        &loaded.config.hotkeys.toggle_overlay,
    );
    let (clickthrough_hk_text, clickthrough_hk_ok) = format_hotkey_status(
        statuses,
        HotkeyAction::ToggleClickThrough,
        &loaded.config.hotkeys.toggle_click_through,
    );
    let (pricecheck_hk_text, pricecheck_hk_ok) = format_hotkey_status(
        statuses,
        HotkeyAction::PriceCheck,
        &loaded.config.hotkeys.price_check,
    );

    window.set_app_version(env!("CARGO_PKG_VERSION").into());
    window.set_click_through(loaded.config.overlay.click_through_on_start);
    window.set_follow_game_focus(loaded.config.overlay.follow_game_focus);
    window.set_toggle_hotkey_text(toggle_hk_text.into());
    window.set_toggle_hotkey_ok(toggle_hk_ok);
    window.set_clickthrough_hotkey_text(clickthrough_hk_text.into());
    window.set_clickthrough_hotkey_ok(clickthrough_hk_ok);
    window.set_pricecheck_hotkey_text(pricecheck_hk_text.into());
    window.set_pricecheck_hotkey_ok(pricecheck_hk_ok);
    window.set_capture_status_text(
        format!(
            "Hover an item in PoE 2 and press {}, or click Parse Clipboard.",
            loaded.config.hotkeys.price_check
        )
        .into(),
    );
    window.set_config_path_text(loaded.path.display().to_string().into());
    window.set_config_warning_text(loaded.warning.clone().unwrap_or_default().into());

    // Wire Slint UI callbacks.
    {
        let weak = window.as_weak();
        window.on_drag_window_requested(move || {
            if let Some(win) = weak.upgrade() {
                let _ = win.window().with_winit_window(|winit_win| {
                    if let Err(err) = winit_win.drag_window() {
                        warn!(error = %err, "drag_window failed");
                    }
                });
            }
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_toggle_click_through_requested(move || {
            let _ = tx.send(AppCommand::ToggleClickThrough);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_toggle_follow_focus_requested(move || {
            let _ = tx.send(AppCommand::ToggleFollowFocus);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_open_config_dir_requested(move || {
            let _ = tx.send(AppCommand::OpenConfigDir);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_refresh_diagnostics_requested(move || {
            let _ = tx.send(AppCommand::RefreshDiagnostics);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_parse_clipboard_requested(move || {
            let _ = tx.send(AppCommand::ParseClipboard);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_hide_requested(move || {
            let _ = tx.send(AppCommand::HideOverlay);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_quit_requested(move || {
            let _ = tx.send(AppCommand::Quit);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.window().on_close_requested(move || {
            let _ = tx.send(AppCommand::HideOverlay);
            CloseRequestResponse::HideWindow
        });
    }

    // Apply Win32 HWND overlay styles as soon as winit realizes the native window.
    {
        let weak = window.as_weak();
        let handle = Arc::clone(&shared_handle);
        let initial_click_through = loaded.config.overlay.click_through_on_start;
        let tx = cmd_tx.clone();
        slint::spawn_local(async move {
            if let Some(win) = weak.upgrade()
                && let Ok(winit_window) = win.window().winit_window().await
            {
                ensure_win32_overlay_setup(&winit_window, &handle, initial_click_through);
                let _ = tx.send(AppCommand::RefreshDiagnostics);
            }
        })
        .context("failed to schedule winit HWND initialization")?;
    }

    // Spawn background tokio runtime for focus gate polling, clipboard capture, and orchestration.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_name("poqol-worker")
        .enable_all()
        .build()
        .context("failed to build tokio runtime")?;

    let initial_visible = loaded.config.overlay.show_on_startup;
    let initial_click_through = loaded.config.overlay.click_through_on_start;
    let orchestrator_state = OrchestratorState {
        config: loaded.config,
        config_path: loaded.path,
        user_visible: initial_visible,
        actually_visible: initial_visible,
        suppressed_by_focus: false,
        click_through: initial_click_through,
        last_focus_state: None,
        capturing: Arc::new(AtomicBool::new(false)),
    };

    let orchestrator_handle = runtime.spawn(run_orchestrator(
        cmd_rx,
        window.as_weak(),
        Arc::clone(&shared_handle),
        orchestrator_state,
    ));

    if initial_visible {
        window
            .show()
            .context("failed to show initial overlay window")?;
    }

    let loop_result =
        slint::run_event_loop_until_quit().context("Slint event loop exited with error");

    // Clean shutdown of worker, Win32 subclass, tray, and hotkeys.
    let _ = cmd_tx.send(AppCommand::Quit);
    orchestrator_handle.abort();
    drop(runtime);

    if let Some(hwnd) = shared_handle.get() {
        remove_overlay_subclass(hwnd);
    }
    MAIN_TRAY.with(|slot| {
        *slot.borrow_mut() = None;
    });
    drop(hotkeys);

    loop_result
}
