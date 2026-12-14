#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod config;
mod logging;
mod mods_tab;
mod price_check;
mod regex_tab;
mod settings_tab;
mod trade_assistant;
mod updater;

use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::time::Duration;

use anyhow::Context;
use core_types::{
    AppConfig, Locale, PriceCurrencyFilter, PriceListing, SearchProfile, TradeSearchOutcome,
    UiTheme,
};
use item_parser::parse_item;
use log_watcher::{LogEvent, LogWatcherHandle, detect_client_log_path, spawn_watcher};
use price_check::PriceCheckSession;
use raw_window_handle::HasWindowHandle;
use serde_json::json;
use slint::winit_030::{WinitWindowAccessor, winit};
use slint::{CloseRequestResponse, ComponentHandle, Weak};
use tokio::sync::mpsc;
use tracing::{error, info, warn};
use trade_client::TradeClient;
use trade_client::data_cache::TradeDictionaries;
use trade_client::query_builder::build_browser_trade_url;
use trade_client::rate_limiter::RateLimitStatus;
use win_platform::Hwnd;
use win_platform::clipboard::{
    ClipboardCaptureConfig, capture_item_text, paste_search_text_to_game, read_clipboard_text,
    send_chat_command_to_game, write_clipboard_text,
};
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

pub use ui::{
    AppWindow, CraftModRow, CraftTagChip, ListedItemModLine, PriceModFilterRow, RegexModRow,
    RegexPresetItem, TradeListingRow, TradeWhisperRow,
};

thread_local! {
    static MAIN_TRAY: RefCell<Option<OverlayTray>> = const { RefCell::new(None) };
    static MAIN_HOTKEYS: RefCell<Option<OverlayHotkeys>> = const { RefCell::new(None) };
}

#[derive(Debug)]
enum AppCommand {
    ToggleOverlay,
    HideOverlay,
    ToggleClickThrough,
    ToggleFollowFocus,
    CaptureItem,
    ParseClipboard,
    ItemParsed {
        item: Box<core_types::Item>,
        source_label: String,
        ensure_visible: bool,
    },
    CycleLeague,
    SelectProfile(i32),
    SelectPriceCurrency(i32),
    TogglePropFilter(String),
    ToggleModFilter(i32),
    NudgeModMin(i32, i32),
    EditModMin(i32, String),
    EditModMax(i32, String),
    SearchTrade,
    OpenTradeBrowser,
    InspectListing(i32),
    CloseListingPreview,
    LoadMoreListings,
    LoadMoreFinished {
        generation: u64,
        fetched_delta: usize,
        result: Result<Vec<PriceListing>, String>,
    },
    DictionariesLoaded {
        locale: Locale,
        summary: String,
        ensure_active_session_updated: bool,
    },
    NinjaRefreshed {
        league: String,
        summary: String,
    },
    TradeSearchFinished {
        generation: u64,
        result: Result<TradeSearchOutcome, String>,
    },
    OpenConfigDir,
    RefreshDiagnostics,
    OpenRegex,
    RegexSelectCategory(i32),
    RegexToggleLocale,
    RegexSelectLogic(i32),
    RegexToggleYofication,
    RegexSelectAffixFilter(i32),
    RegexSearchChanged(String),
    RegexSetRowState(String, i32),
    RegexEditMin(String, String),
    RegexEditMax(String, String),
    RegexWsTier(i32),
    RegexWsRarity(i32),
    RegexWsCorrupted(i32),
    RegexWsDelirious,
    RegexSelectPart(i32),
    RegexClear,
    RegexCopy,
    RegexPasteGame,
    RegexSavePreset,
    RegexApplyPreset(String),
    RegexDeletePreset(String),
    RegexStatusUpdated(String),
    CraftCyclePool(i32),
    CraftUseItem,
    CraftToggleLocale,
    CraftToggleIlvlFilter,
    CraftSelectSource(i32),
    CraftToggleHideBlocked,
    CraftSelectTag(String),
    CraftSearchChanged(String),
    CraftToggleExpand(String),
    CraftAddToRegex {
        regex_fragment: String,
        label: String,
    },
    CraftOpenPoe2db,
    ClientLogEvent(LogEvent),
    TradeRunMacro {
        entry_id: i32,
        action_key: String,
    },
    TradeDismiss(i32),
    TradeClearAll,
    TradeSelectFilter(i32),
    TradeStatusUpdated(String),
    SettingsLeagueEdited(String),
    SettingsToggleLocale,
    SettingsSelectTheme(i32),
    SettingsToggleFollowFocus,
    SettingsToggleClickThroughStart,
    SettingsToggleShowStartup,
    SettingsToggleAutoUpdate,
    SettingsToggleAutoSearch,
    SettingsClientLogEdited(String),
    SettingsAutoDetectLog,
    SettingsHkToggleEdited(String),
    SettingsHkClickThroughEdited(String),
    SettingsHkPriceCheckEdited(String),
    SettingsHkRegexEdited(String),
    SettingsSave,
    CheckUpdates,
    UpdateCheckFinished(Result<updater::UpdateCheckOutcome, String>),
    DownloadUpdate,
    UpdateDownloadFinished(Result<PathBuf, String>),
    OpenReleasesPage,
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
    trade_client: Arc<TradeClient>,
    active_league: Arc<std::sync::RwLock<String>>,
    trade_data_status: String,
    ninja_status: String,
    session: Option<PriceCheckSession>,
    active_search_task: Option<tokio::task::JoinHandle<()>>,
    regex_tab: regex_tab::RegexTabState,
    mods_tab: mods_tab::ModsTabState,
    trade_assistant: trade_assistant::TradeAssistantState,
    settings_tab: settings_tab::SettingsTabState,
    log_watcher: Option<LogWatcherHandle>,
    user_agent: String,
    app_dir: PathBuf,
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

fn push_regex_to_ui(weak_window: &Weak<AppWindow>, snapshot: regex_tab::RegexUiSnapshot) {
    let weak = weak_window.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = weak.upgrade() {
            snapshot.apply_to(&win);
        }
    });
}

fn push_mods_to_ui(weak_window: &Weak<AppWindow>, snapshot: mods_tab::ModsUiSnapshot) {
    let weak = weak_window.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = weak.upgrade() {
            snapshot.apply_to(&win);
        }
    });
}

fn push_trade_assistant_to_ui(
    weak_window: &Weak<AppWindow>,
    snapshot: trade_assistant::TradeUiSnapshot,
) {
    let weak = weak_window.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = weak.upgrade() {
            snapshot.apply_to(&win);
        }
    });
}

fn push_settings_to_ui(weak_window: &Weak<AppWindow>, snapshot: settings_tab::SettingsUiSnapshot) {
    let weak = weak_window.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = weak.upgrade() {
            snapshot.apply_to(&win);
        }
    });
}

fn make_hotkey_bindings(cfg: &AppConfig) -> Vec<(HotkeyAction, String)> {
    vec![
        (
            HotkeyAction::ToggleOverlay,
            cfg.hotkeys.toggle_overlay.clone(),
        ),
        (
            HotkeyAction::ToggleClickThrough,
            cfg.hotkeys.toggle_click_through.clone(),
        ),
        (HotkeyAction::PriceCheck, cfg.hotkeys.price_check.clone()),
        (HotkeyAction::OpenRegex, cfg.hotkeys.open_regex.clone()),
    ]
}

fn install_hotkey_handler(hk: &OverlayHotkeys, cmd_tx: mpsc::UnboundedSender<AppCommand>) {
    hk.install_handler(move |action| {
        let cmd = match action {
            HotkeyAction::ToggleOverlay => AppCommand::ToggleOverlay,
            HotkeyAction::ToggleClickThrough => AppCommand::ToggleClickThrough,
            HotkeyAction::PriceCheck => AppCommand::CaptureItem,
            HotkeyAction::OpenRegex => AppCommand::OpenRegex,
        };
        let _ = cmd_tx.send(cmd);
    });
}

fn apply_hotkey_statuses_on_ui(
    win: &AppWindow,
    cfg: &AppConfig,
    statuses: &[HotkeyRegistrationStatus],
) {
    let (toggle_hk_text, toggle_hk_ok) = format_hotkey_status(
        statuses,
        HotkeyAction::ToggleOverlay,
        &cfg.hotkeys.toggle_overlay,
    );
    let (clickthrough_hk_text, clickthrough_hk_ok) = format_hotkey_status(
        statuses,
        HotkeyAction::ToggleClickThrough,
        &cfg.hotkeys.toggle_click_through,
    );
    let (pricecheck_hk_text, pricecheck_hk_ok) =
        format_hotkey_status(statuses, HotkeyAction::PriceCheck, &cfg.hotkeys.price_check);
    let (regex_hk_text, regex_hk_ok) =
        format_hotkey_status(statuses, HotkeyAction::OpenRegex, &cfg.hotkeys.open_regex);

    win.set_toggle_hotkey_text(toggle_hk_text.into());
    win.set_toggle_hotkey_ok(toggle_hk_ok);
    win.set_clickthrough_hotkey_text(clickthrough_hk_text.into());
    win.set_clickthrough_hotkey_ok(clickthrough_hk_ok);
    win.set_pricecheck_hotkey_text(pricecheck_hk_text.into());
    win.set_pricecheck_hotkey_ok(pricecheck_hk_ok);
    win.set_regex_hotkey_text(regex_hk_text.into());
    win.set_regex_hotkey_ok(regex_hk_ok);
    win.set_capture_status_text(
        format!(
            "Hover an item in PoE 2 and press {}, or click Parse Clipboard.",
            cfg.hotkeys.price_check
        )
        .into(),
    );
}

fn restart_log_watcher(state: &mut OrchestratorState, cmd_tx: &mpsc::UnboundedSender<AppCommand>) {
    state.log_watcher = None;
    let candidate = state
        .config
        .client_log_path
        .clone()
        .or_else(detect_client_log_path);

    let Some(path) = candidate else {
        state
            .trade_assistant
            .set_watcher_status("Client.txt not detected — configure path in Settings.".to_owned());
        return;
    };

    let tx = cmd_tx.clone();
    match spawn_watcher(path.clone(), move |ev| {
        let _ = tx.send(AppCommand::ClientLogEvent(ev));
    }) {
        Ok(handle) => {
            state
                .trade_assistant
                .set_watcher_status(format!("Watching {}", path.display()));
            state.log_watcher = Some(handle);
        }
        Err(err) => {
            warn!(error = %err, path = %path.display(), "Failed to start Client.txt watcher");
            state.trade_assistant.set_watcher_status(format!(
                "Client.txt watcher error ({}): {err}",
                path.display()
            ));
        }
    }
}

fn spawn_update_check(user_agent: String, cmd_tx: &mpsc::UnboundedSender<AppCommand>) {
    let tx = cmd_tx.clone();
    tokio::spawn(async move {
        let res = updater::check_latest_release(&user_agent).await;
        let _ = tx.send(AppCommand::UpdateCheckFinished(res));
    });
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

fn push_parsed_error(weak_window: &Weak<AppWindow>, message: String) {
    let weak = weak_window.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = weak.upgrade() {
            win.set_capture_has_error(true);
            win.set_capture_status_text(message.into());
            win.set_active_tab(1);
        }
    });
}

fn push_trade_status_to_ui(
    weak_window: &Weak<AppWindow>,
    league: String,
    trade_data_status: String,
    ninja_status: String,
) {
    let weak = weak_window.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = weak.upgrade() {
            win.set_league_text(league.into());
            win.set_trade_data_status_text(trade_data_status.into());
            win.set_ninja_status_text(ninja_status.into());
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn push_session_to_ui(
    weak_window: &Weak<AppWindow>,
    shared_handle: &Arc<SharedOverlayHandle>,
    session: &PriceCheckSession,
    dicts: &Arc<TradeDictionaries>,
    ensure_visible: bool,
    click_through: bool,
    update_mod_model: bool,
    switch_to_price_tab: bool,
) {
    let weak = weak_window.clone();
    let handle = Arc::clone(shared_handle);
    let session_clone = session.clone();
    let dicts_clone = Arc::clone(dicts);
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = weak.upgrade() {
            session_clone.apply_to(&win, &dicts_clone, update_mod_model);
            if ensure_visible {
                set_window_visibility_on_ui(&win, &handle, true, click_through);
            }
            if switch_to_price_tab {
                win.set_active_tab(1);
            }
        }
    });
}

fn push_rate_limit_to_ui(weak_window: &Weak<AppWindow>, status: RateLimitStatus) {
    let weak = weak_window.clone();
    let _ = slint::invoke_from_event_loop(move || {
        if let Some(win) = weak.upgrade() {
            win.set_trade_in_cooldown(status.cooldown_secs > 0);
            win.set_trade_quota_text(status.summary.into());
        }
    });
}

fn trigger_trade_search(
    session: &mut PriceCheckSession,
    active_search_task: &mut Option<tokio::task::JoinHandle<()>>,
    trade_client: &Arc<TradeClient>,
    cmd_tx: &mpsc::UnboundedSender<AppCommand>,
    is_auto_search: bool,
) {
    if let Some(prev) = active_search_task.take() {
        prev.abort();
    }

    session.search_generation = session.search_generation.wrapping_add(1);
    session.inspected_listing_idx = None;
    session.loading_more = false;
    session.trade_loading = true;
    session.trade_error = None;
    session.trade_status = if is_auto_search {
        "Waiting briefly before Trade2 search...".to_owned()
    } else {
        "Searching Trade2 API...".to_owned()
    };

    let generation = session.search_generation;
    let client = Arc::clone(trade_client);
    let locale = session.item.locale;
    let league = session.filters.league.clone();
    let query_json = session.last_query_json.clone();
    let tx = cmd_tx.clone();

    *active_search_task = Some(tokio::spawn(async move {
        if is_auto_search {
            tokio::time::sleep(Duration::from_millis(350)).await;
        }
        let result = client
            .search_and_fetch_with_options(locale, &league, &query_json, 10, !is_auto_search)
            .await
            .map_err(|err| err.to_string());
        let _ = tx.send(AppCommand::TradeSearchFinished { generation, result });
    }));
}

fn spawn_dictionary_load(
    trade_client: &Arc<TradeClient>,
    locale: Locale,
    cmd_tx: &mpsc::UnboundedSender<AppCommand>,
    update_session: bool,
) {
    let client = Arc::clone(trade_client);
    let tx = cmd_tx.clone();
    tokio::spawn(async move {
        let summary = match client.load_dictionaries(locale).await {
            Ok(dicts) => {
                format!(
                    "Dictionaries ({}): {} leagues, {} stats",
                    locale.code().to_uppercase(),
                    dicts.leagues.len(),
                    dicts.total_stat_count()
                )
            }
            Err(err) => {
                warn!(error = %err, ?locale, "Failed to load Trade2 dictionaries");
                format!(
                    "Dictionaries ({}): offline/error ({err})",
                    locale.code().to_uppercase()
                )
            }
        };
        let _ = tx.send(AppCommand::DictionariesLoaded {
            locale,
            summary,
            ensure_active_session_updated: update_session,
        });
    });
}

fn spawn_ninja_refresh_once(
    trade_client: &Arc<TradeClient>,
    league: String,
    force: bool,
    cmd_tx: &mpsc::UnboundedSender<AppCommand>,
) {
    let client = Arc::clone(trade_client);
    let tx = cmd_tx.clone();
    tokio::spawn(async move {
        let summary = match client.refresh_ninja(&league, force).await {
            Ok(count) => format!("poe.ninja ({league}): {count} items priced"),
            Err(err) => {
                warn!(error = %err, %league, "poe.ninja refresh failed");
                format!("poe.ninja ({league}): unavailable ({err})")
            }
        };
        let _ = tx.send(AppCommand::NinjaRefreshed { league, summary });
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
    cmd_tx: mpsc::UnboundedSender<AppCommand>,
    mut rx: mpsc::UnboundedReceiver<AppCommand>,
    weak_window: Weak<AppWindow>,
    shared_handle: Arc<SharedOverlayHandle>,
    mut state: OrchestratorState,
) {
    // Initial background sync: Trade2 static/stats dictionaries + periodic poe.ninja/poe2 snapshot
    // + streaming Client.txt watcher + optional startup GitHub Releases check.
    restart_log_watcher(&mut state, &cmd_tx);
    push_trade_assistant_to_ui(&weak_window, state.trade_assistant.snapshot());

    if state.config.check_updates_on_startup {
        state.settings_tab.update_busy = true;
        push_settings_to_ui(&weak_window, state.settings_tab.snapshot(false));
        spawn_update_check(state.user_agent.clone(), &cmd_tx);
    }

    spawn_dictionary_load(&state.trade_client, state.config.locale, &cmd_tx, false);
    {
        let client = Arc::clone(&state.trade_client);
        let active_league = Arc::clone(&state.active_league);
        let tx = cmd_tx.clone();
        tokio::spawn(async move {
            loop {
                let league = active_league
                    .read()
                    .map(|g| g.clone())
                    .unwrap_or_else(|_| "Standard".to_owned());

                let (ok_non_empty, summary) = match client.refresh_ninja(&league, false).await {
                    Ok(count) if count > 0 => {
                        (true, format!("poe.ninja ({league}): {count} items priced"))
                    }
                    Ok(_) => (
                        false,
                        format!("poe.ninja ({league}): 0 items returned, retrying soon"),
                    ),
                    Err(err) => {
                        warn!(error = %err, %league, "Periodic poe.ninja refresh failed");
                        (
                            false,
                            format!("poe.ninja ({league}): syncing failed ({err})"),
                        )
                    }
                };
                let _ = tx.send(AppCommand::NinjaRefreshed { league, summary });

                let sleep_secs = if ok_non_empty { 30 * 60 } else { 30 };
                tokio::time::sleep(Duration::from_secs(sleep_secs)).await;
            }
        });
    }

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
                        let tx = cmd_tx.clone();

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
                                        let _ = tx.send(AppCommand::ItemParsed {
                                            item: Box::new(item),
                                            source_label,
                                            ensure_visible: true,
                                        });
                                    }
                                    Err(err) => {
                                        warn!(error = %err, "Failed to parse captured item text");
                                        push_parsed_error(&weak, format!("Parse error: {err}"));
                                    }
                                },
                                Ok(Err(err)) => {
                                    warn!(error = %err, "Item clipboard capture failed");
                                    push_parsed_error(&weak, format!("Capture failed: {err}"));
                                }
                                Err(err) => {
                                    error!(error = %err, "Clipboard capture worker panicked");
                                }
                            }
                        });
                    }
                    AppCommand::ParseClipboard => {
                        let weak = weak_window.clone();
                        let tx = cmd_tx.clone();
                        tokio::spawn(async move {
                            let read = tokio::task::spawn_blocking(read_clipboard_text).await;
                            match read {
                                Ok(Ok(raw)) => match parse_item(&raw) {
                                    Ok(item) => {
                                        let _ = tx.send(AppCommand::ItemParsed {
                                            item: Box::new(item),
                                            source_label: "Parsed from clipboard".to_owned(),
                                            ensure_visible: false,
                                        });
                                    }
                                    Err(err) => {
                                        push_parsed_error(
                                            &weak,
                                            format!("Clipboard is not a PoE 2 item: {err}"),
                                        );
                                    }
                                },
                                Ok(Err(err)) => {
                                    push_parsed_error(&weak, format!("Clipboard read error: {err}"));
                                }
                                Err(err) => {
                                    error!(error = %err, "Clipboard read worker panicked");
                                }
                            }
                        });
                    }
                    AppCommand::ItemParsed {
                        item,
                        source_label,
                        ensure_visible,
                    } => {
                        info!(
                            base_type = %item.base_type,
                            rarity = ?item.rarity,
                            category = ?item.category,
                            locale = ?item.locale,
                            mods = item.mods.len(),
                            advanced = item.has_advanced_mod_desc,
                            source = %source_label,
                            "Parsed PoE 2 item"
                        );

                        state.mods_tab.set_item((*item).clone());
                        push_mods_to_ui(&weak_window, state.mods_tab.snapshot());

                        let dicts = state.trade_client.dictionaries_cached(item.locale);
                        if dicts.total_stat_count() == 0 {
                            spawn_dictionary_load(&state.trade_client, item.locale, &cmd_tx, true);
                        }
                        let ninja = state.trade_client.ninja_snapshot();
                        let mut session = PriceCheckSession::new_from_item(
                            *item,
                            &state.config.league,
                            state.config.price_currency,
                            &dicts,
                            &ninja,
                        );
                        if state.config.auto_search_trade {
                            if session.should_auto_search_trade() {
                                trigger_trade_search(
                                    &mut session,
                                    &mut state.active_search_task,
                                    &state.trade_client,
                                    &cmd_tx,
                                    true,
                                );
                            }
                        } else if session.should_auto_search_trade() {
                            session.trade_status =
                                "Auto-search disabled in Settings. Adjust filters and click Search Trade."
                                    .to_owned();
                        }
                        push_session_to_ui(
                            &weak_window,
                            &shared_handle,
                            &session,
                            &dicts,
                            ensure_visible,
                            state.click_through,
                            true,
                            true,
                        );
                        state.session = Some(session);
                    }
                    AppCommand::CycleLeague => {
                        let dicts = state.trade_client.dictionaries_cached(state.config.locale);
                        let mut leagues: Vec<String> =
                            dicts.leagues.iter().map(|l| l.id.clone()).collect();
                        if leagues.is_empty() {
                            leagues.push("Standard".to_owned());
                        }
                        let next_league = match leagues
                            .iter()
                            .position(|l| l == &state.config.league)
                        {
                            Some(idx) => leagues[(idx + 1) % leagues.len()].clone(),
                            None => leagues[0].clone(),
                        };

                        if next_league != state.config.league {
                            state.config.league = next_league.clone();
                            state.settings_tab.sync_from_config(&state.config);
                            push_settings_to_ui(&weak_window, state.settings_tab.snapshot(true));
                            if let Ok(mut guard) = state.active_league.write() {
                                *guard = next_league.clone();
                            }
                            if let Err(err) = config::save_at(&state.config_path, &state.config) {
                                warn!(error = %err, "Failed to persist selected league");
                            }
                            state.ninja_status =
                                format!("poe.ninja ({next_league}): refreshing...");
                            push_trade_status_to_ui(
                                &weak_window,
                                next_league.clone(),
                                state.trade_data_status.clone(),
                                state.ninja_status.clone(),
                            );
                            let ninja = state.trade_client.ninja_snapshot();
                            if let Some(ref mut session) = state.session {
                                session.set_league(&next_league, &dicts, &ninja);
                                push_session_to_ui(
                                    &weak_window,
                                    &shared_handle,
                                    session,
                                    &dicts,
                                    false,
                                    state.click_through,
                                    false,
                                    false,
                                );
                            }
                            spawn_ninja_refresh_once(
                                &state.trade_client,
                                next_league,
                                true,
                                &cmd_tx,
                            );
                        }
                    }
                    AppCommand::SelectProfile(index) => {
                        if let Some(ref mut session) = state.session {
                            let profile = SearchProfile::from_index(index);
                            let dicts = state.trade_client.dictionaries_cached(session.item.locale);
                            session.switch_profile(profile, &dicts);
                            session.trade_error = None;
                            session.trade_status = format!(
                                "Switched preset to {}. Click Search Trade to run.",
                                profile.label()
                            );
                            push_session_to_ui(
                                &weak_window,
                                &shared_handle,
                                session,
                                &dicts,
                                false,
                                state.click_through,
                                true,
                                false,
                            );
                        }
                    }
                    AppCommand::SelectPriceCurrency(index) => {
                        let currency = PriceCurrencyFilter::from_index(index);
                        if state.config.price_currency != currency {
                            state.config.price_currency = currency;
                            if let Err(err) = config::save_at(&state.config_path, &state.config) {
                                warn!(error = %err, "Failed to persist selected price currency");
                            }
                        }
                        if let Some(ref mut session) = state.session {
                            if session.set_price_currency(currency) {
                                let dicts =
                                    state.trade_client.dictionaries_cached(session.item.locale);
                                push_session_to_ui(
                                    &weak_window,
                                    &shared_handle,
                                    session,
                                    &dicts,
                                    false,
                                    state.click_through,
                                    false,
                                    false,
                                );
                            }
                        } else {
                            let weak = weak_window.clone();
                            let currency_idx = currency.to_index();
                            let currency_label = currency.label().to_owned();
                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(win) = weak.upgrade() {
                                    win.set_active_price_currency(currency_idx);
                                    win.set_active_price_currency_label(currency_label.into());
                                }
                            });
                        }
                    }
                    AppCommand::TogglePropFilter(key) => {
                        if let Some(ref mut session) = state.session
                            && session.toggle_prop(&key)
                        {
                            let dicts = state.trade_client.dictionaries_cached(session.item.locale);
                            push_session_to_ui(
                                &weak_window,
                                &shared_handle,
                                session,
                                &dicts,
                                false,
                                state.click_through,
                                false,
                                false,
                            );
                        }
                    }
                    AppCommand::ToggleModFilter(idx) => {
                        if let Some(ref mut session) = state.session
                            && let Ok(index) = usize::try_from(idx)
                            && session.toggle_mod(index)
                        {
                            let dicts = state.trade_client.dictionaries_cached(session.item.locale);
                            push_session_to_ui(
                                &weak_window,
                                &shared_handle,
                                session,
                                &dicts,
                                false,
                                state.click_through,
                                true,
                                false,
                            );
                        }
                    }
                    AppCommand::NudgeModMin(idx, delta) => {
                        if let Some(ref mut session) = state.session
                            && let Ok(index) = usize::try_from(idx)
                            && session.nudge_mod_min(index, delta)
                        {
                            let dicts = state.trade_client.dictionaries_cached(session.item.locale);
                            push_session_to_ui(
                                &weak_window,
                                &shared_handle,
                                session,
                                &dicts,
                                false,
                                state.click_through,
                                true,
                                false,
                            );
                        }
                    }
                    AppCommand::EditModMin(idx, text) => {
                        if let Some(ref mut session) = state.session
                            && let Ok(index) = usize::try_from(idx)
                        {
                            session.set_mod_min_text(index, &text);
                        }
                    }
                    AppCommand::EditModMax(idx, text) => {
                        if let Some(ref mut session) = state.session
                            && let Ok(index) = usize::try_from(idx)
                        {
                            session.set_mod_max_text(index, &text);
                        }
                    }
                    AppCommand::SearchTrade => {
                        if let Some(ref mut session) = state.session {
                            let dicts = state.trade_client.dictionaries_cached(session.item.locale);
                            trigger_trade_search(
                                session,
                                &mut state.active_search_task,
                                &state.trade_client,
                                &cmd_tx,
                                false,
                            );
                            push_session_to_ui(
                                &weak_window,
                                &shared_handle,
                                session,
                                &dicts,
                                false,
                                state.click_through,
                                false,
                                false,
                            );
                        }
                    }
                    AppCommand::InspectListing(idx) => {
                        if let Some(ref mut session) = state.session
                            && let Ok(index) = usize::try_from(idx)
                            && session.select_listing(index)
                        {
                            let dicts = state.trade_client.dictionaries_cached(session.item.locale);
                            push_session_to_ui(
                                &weak_window,
                                &shared_handle,
                                session,
                                &dicts,
                                false,
                                state.click_through,
                                false,
                                false,
                            );
                        }
                    }
                    AppCommand::CloseListingPreview => {
                        if let Some(ref mut session) = state.session
                            && session.close_listing_preview()
                        {
                            let dicts = state.trade_client.dictionaries_cached(session.item.locale);
                            push_session_to_ui(
                                &weak_window,
                                &shared_handle,
                                session,
                                &dicts,
                                false,
                                state.click_through,
                                false,
                                false,
                            );
                        }
                    }
                    AppCommand::LoadMoreListings => {
                        if let Some(ref mut session) = state.session
                            && !session.trade_loading
                            && !session.loading_more
                            && let Some((query_id, ids)) = session.next_fetch_batch()
                        {
                            let generation = session.search_generation;
                            let fetched_delta = ids.len();
                            session.loading_more = true;
                            session.trade_error = None;
                            let client = Arc::clone(&state.trade_client);
                            let locale = session.item.locale;
                            let dicts = client.dictionaries_cached(locale);
                            let tx = cmd_tx.clone();
                            push_session_to_ui(
                                &weak_window,
                                &shared_handle,
                                session,
                                &dicts,
                                false,
                                state.click_through,
                                false,
                                false,
                            );
                            tokio::spawn(async move {
                                let result = client
                                    .fetch_more_listings(locale, &query_id, &ids)
                                    .await
                                    .map_err(|err| err.to_string());
                                let _ = tx.send(AppCommand::LoadMoreFinished {
                                    generation,
                                    fetched_delta,
                                    result,
                                });
                            });
                        }
                    }
                    AppCommand::LoadMoreFinished {
                        generation,
                        fetched_delta,
                        result,
                    } => {
                        if let Some(ref mut session) = state.session
                            && session.search_generation == generation
                        {
                            match result {
                                Ok(more) => {
                                    session.trade_error = None;
                                    session.append_more_listings(more, fetched_delta);
                                }
                                Err(err_msg) => {
                                    session.loading_more = false;
                                    session.trade_loading = false;
                                    session.trade_error = Some(err_msg);
                                }
                            }
                            let dicts = state.trade_client.dictionaries_cached(session.item.locale);
                            push_session_to_ui(
                                &weak_window,
                                &shared_handle,
                                session,
                                &dicts,
                                false,
                                state.click_through,
                                false,
                                false,
                            );
                            push_rate_limit_to_ui(
                                &weak_window,
                                state.trade_client.rate_limiter().status_summary(),
                            );
                        }
                    }
                    AppCommand::OpenTradeBrowser => {
                        let url = if let Some(ref session) = state.session {
                            session.browser_url()
                        } else {
                            build_browser_trade_url(
                                state.config.locale,
                                &state.config.league,
                                None,
                                &json!({}),
                            )
                        };
                        if let Err(err) = webbrowser::open(&url) {
                            warn!(error = %err, %url, "Failed to open Trade2 URL in browser");
                            if let Some(ref mut session) = state.session {
                                let dicts =
                                    state.trade_client.dictionaries_cached(session.item.locale);
                                session.trade_error =
                                    Some(format!("Failed to launch browser: {err}"));
                                push_session_to_ui(
                                    &weak_window,
                                    &shared_handle,
                                    session,
                                    &dicts,
                                    false,
                                    state.click_through,
                                    false,
                                    false,
                                );
                            }
                        }
                    }
                    AppCommand::DictionariesLoaded {
                        locale,
                        summary,
                        ensure_active_session_updated,
                    } => {
                        state.trade_data_status = summary;
                        push_trade_status_to_ui(
                            &weak_window,
                            state.config.league.clone(),
                            state.trade_data_status.clone(),
                            state.ninja_status.clone(),
                        );
                        if ensure_active_session_updated
                            && let Some(ref mut session) = state.session
                            && session.item.locale == locale
                            && !session.trade_loading
                            && session.last_outcome.is_none()
                            && session.stat_filters.iter().any(|sf| sf.stat_id.is_none())
                        {
                            let dicts = state.trade_client.dictionaries_cached(locale);
                            session.switch_profile(session.filters.profile, &dicts);
                            push_session_to_ui(
                                &weak_window,
                                &shared_handle,
                                session,
                                &dicts,
                                false,
                                state.click_through,
                                true,
                                false,
                            );
                        }
                    }
                    AppCommand::NinjaRefreshed { league, summary } => {
                        if league == state.config.league {
                            state.ninja_status = summary;
                            push_trade_status_to_ui(
                                &weak_window,
                                state.config.league.clone(),
                                state.trade_data_status.clone(),
                                state.ninja_status.clone(),
                            );
                            if let Some(ref mut session) = state.session {
                                let dicts =
                                    state.trade_client.dictionaries_cached(session.item.locale);
                                let ninja = state.trade_client.ninja_snapshot();
                                session.ninja_price = ninja.lookup_item(&session.item, &dicts);
                                push_session_to_ui(
                                    &weak_window,
                                    &shared_handle,
                                    session,
                                    &dicts,
                                    false,
                                    state.click_through,
                                    false,
                                    false,
                                );
                            }
                        }
                    }
                    AppCommand::TradeSearchFinished { generation, result } => {
                        if let Some(ref mut session) = state.session
                            && session.search_generation == generation
                        {
                            state.active_search_task = None;
                            session.trade_loading = false;
                            session.inspected_listing_idx = None;
                            match result {
                                Ok(outcome) => {
                                    session.trade_error = None;
                                    session.query_dirty = false;
                                    session.trade_status = if outcome.total == 0 {
                                        "No matching listings found. Try Broad profile or relax a modifier filter.".to_owned()
                                    } else {
                                        String::new()
                                    };
                                    session.last_outcome = Some(outcome);
                                }
                                Err(err_msg) => {
                                    session.trade_error = Some(err_msg);
                                    session.trade_status.clear();
                                }
                            }
                            let dicts = state.trade_client.dictionaries_cached(session.item.locale);
                            push_session_to_ui(
                                &weak_window,
                                &shared_handle,
                                session,
                                &dicts,
                                false,
                                state.click_through,
                                false,
                                false,
                            );
                            push_rate_limit_to_ui(
                                &weak_window,
                                state.trade_client.rate_limiter().status_summary(),
                            );
                        }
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
                    AppCommand::OpenRegex => {
                        state.user_visible = true;
                        state.suppressed_by_focus = false;
                        state.actually_visible = true;

                        let weak = weak_window.clone();
                        let handle = Arc::clone(&shared_handle);
                        let click_through = state.click_through;
                        let snap = state.regex_tab.snapshot(true);
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(win) = weak.upgrade() {
                                win.set_active_tab(2);
                                snap.apply_to(&win);
                                set_window_visibility_on_ui(&win, &handle, true, click_through);
                            }
                        });
                        info!("Opened Built-in Regex Generator tab via hotkey");
                    }
                    AppCommand::RegexSelectCategory(idx) => {
                        state.regex_tab.select_category(idx);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(true));
                    }
                    AppCommand::RegexToggleLocale => {
                        state.regex_tab.toggle_locale();
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(true));
                    }
                    AppCommand::RegexSelectLogic(idx) => {
                        state.regex_tab.select_logic(idx);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(true));
                    }
                    AppCommand::RegexToggleYofication => {
                        state.regex_tab.toggle_yofication();
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(false));
                    }
                    AppCommand::RegexSelectAffixFilter(idx) => {
                        state.regex_tab.select_affix_filter(idx);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(true));
                    }
                    AppCommand::RegexSearchChanged(query) => {
                        state.regex_tab.set_search_query(query);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(true));
                    }
                    AppCommand::RegexSetRowState(id, st) => {
                        state.regex_tab.set_row_state(&id, st);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(true));
                    }
                    AppCommand::RegexEditMin(id, val) => {
                        state.regex_tab.edit_min(&id, val);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(false));
                    }
                    AppCommand::RegexEditMax(id, val) => {
                        state.regex_tab.edit_max(&id, val);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(false));
                    }
                    AppCommand::RegexWsTier(tier) => {
                        state.regex_tab.set_ws_tier(tier);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(false));
                    }
                    AppCommand::RegexWsRarity(rarity) => {
                        state.regex_tab.set_ws_rarity(rarity);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(false));
                    }
                    AppCommand::RegexWsCorrupted(corrupted) => {
                        state.regex_tab.set_ws_corrupted(corrupted);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(false));
                    }
                    AppCommand::RegexWsDelirious => {
                        state.regex_tab.toggle_ws_delirious();
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(false));
                    }
                    AppCommand::RegexSelectPart(idx) => {
                        state.regex_tab.select_part(idx);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(false));
                    }
                    AppCommand::RegexClear => {
                        state.regex_tab.clear_current();
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(true));
                    }
                    AppCommand::RegexCopy => {
                        let pat = state.regex_tab.active_pattern();
                        if pat.is_empty() {
                            state.regex_tab.set_status_text(
                                "Nothing to copy — select modifiers or quick conditions first."
                                    .to_owned(),
                            );
                            push_regex_to_ui(&weak_window, state.regex_tab.snapshot(false));
                            continue;
                        }
                        let tx = cmd_tx.clone();
                        let char_len = pat.chars().count();
                        tokio::spawn(async move {
                            let res =
                                tokio::task::spawn_blocking(move || write_clipboard_text(&pat))
                                    .await;
                            let msg = match res {
                                Ok(Ok(())) => {
                                    format!("Copied regex ({char_len} chars) to clipboard.")
                                }
                                Ok(Err(err)) => format!("Clipboard write error: {err}"),
                                Err(err) => format!("Clipboard worker panicked: {err}"),
                            };
                            let _ = tx.send(AppCommand::RegexStatusUpdated(msg));
                        });
                    }
                    AppCommand::RegexPasteGame => {
                        let pat = state.regex_tab.active_pattern();
                        if pat.is_empty() {
                            state.regex_tab.set_status_text(
                                "Nothing to paste — select modifiers or quick conditions first."
                                    .to_owned(),
                            );
                            push_regex_to_ui(&weak_window, state.regex_tab.snapshot(false));
                            continue;
                        }
                        let tx = cmd_tx.clone();
                        let char_len = pat.chars().count();
                        tokio::spawn(async move {
                            let res = tokio::task::spawn_blocking(move || {
                                paste_search_text_to_game(&pat)
                            })
                            .await;
                            let msg = match res {
                                Ok(Ok(true)) => format!(
                                    "Pasted {char_len} chars to PoE 2 search (Ctrl+F → Ctrl+V)."
                                ),
                                Ok(Ok(false)) => format!(
                                    "Copied {char_len} chars (PoE 2 window not detected)."
                                ),
                                Ok(Err(err)) => format!("Paste failed: {err}"),
                                Err(err) => format!("Paste worker panicked: {err}"),
                            };
                            let _ = tx.send(AppCommand::RegexStatusUpdated(msg));
                        });
                    }
                    AppCommand::RegexSavePreset => {
                        state.regex_tab.save_current_preset();
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(false));
                    }
                    AppCommand::RegexApplyPreset(id) => {
                        state.regex_tab.apply_preset(&id);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(true));
                    }
                    AppCommand::RegexDeletePreset(id) => {
                        state.regex_tab.delete_preset(&id);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(false));
                    }
                    AppCommand::RegexStatusUpdated(msg) => {
                        state.regex_tab.set_status_text(msg);
                        push_regex_to_ui(&weak_window, state.regex_tab.snapshot(false));
                    }
                    AppCommand::CraftCyclePool(delta) => {
                        state.mods_tab.cycle_pool(delta);
                        push_mods_to_ui(&weak_window, state.mods_tab.snapshot());
                    }
                    AppCommand::CraftUseItem => {
                        state.mods_tab.use_copied_item();
                        push_mods_to_ui(&weak_window, state.mods_tab.snapshot());
                    }
                    AppCommand::CraftToggleLocale => {
                        state.mods_tab.toggle_locale();
                        push_mods_to_ui(&weak_window, state.mods_tab.snapshot());
                    }
                    AppCommand::CraftToggleIlvlFilter => {
                        state.mods_tab.toggle_ilvl_filter();
                        push_mods_to_ui(&weak_window, state.mods_tab.snapshot());
                    }
                    AppCommand::CraftSelectSource(idx) => {
                        state.mods_tab.select_source(idx);
                        push_mods_to_ui(&weak_window, state.mods_tab.snapshot());
                    }
                    AppCommand::CraftToggleHideBlocked => {
                        state.mods_tab.toggle_hide_blocked();
                        push_mods_to_ui(&weak_window, state.mods_tab.snapshot());
                    }
                    AppCommand::CraftSelectTag(tag) => {
                        state.mods_tab.toggle_tag(&tag);
                        push_mods_to_ui(&weak_window, state.mods_tab.snapshot());
                    }
                    AppCommand::CraftSearchChanged(query) => {
                        state.mods_tab.set_search_query(query);
                        push_mods_to_ui(&weak_window, state.mods_tab.snapshot());
                    }
                    AppCommand::CraftToggleExpand(key) => {
                        state.mods_tab.toggle_expand(&key);
                        push_mods_to_ui(&weak_window, state.mods_tab.snapshot());
                    }
                    AppCommand::CraftAddToRegex {
                        regex_fragment,
                        label,
                    } => {
                        state.regex_tab.add_from_mod_db(
                            state.mods_tab.active_pool_slug(),
                            &regex_fragment,
                            &label,
                            state.mods_tab.locale(),
                        );
                        let snap = state.regex_tab.snapshot(true);
                        let weak = weak_window.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(win) = weak.upgrade() {
                                snap.apply_to(&win);
                                win.set_active_tab(2);
                            }
                        });
                    }
                    AppCommand::CraftOpenPoe2db => {
                        let url = state.mods_tab.poe2db_url();
                        if let Err(err) = webbrowser::open(&url) {
                            warn!(error = %err, %url, "Failed to open PoE2DB URL in browser");
                            state
                                .mods_tab
                                .set_status_text(format!("Failed to open browser: {err}"));
                        } else {
                            state.mods_tab.set_status_text(format!("Opened {url}"));
                        }
                        push_mods_to_ui(&weak_window, state.mods_tab.snapshot());
                    }
                    AppCommand::ClientLogEvent(ev) => {
                        if state.trade_assistant.push_log_event(ev) {
                            push_trade_assistant_to_ui(
                                &weak_window,
                                state.trade_assistant.snapshot(),
                            );
                        }
                    }
                    AppCommand::TradeRunMacro {
                        entry_id,
                        action_key,
                    } => {
                        let Some(kind) = trade_assistant::TradeMacroKind::from_key(&action_key)
                        else {
                            continue;
                        };
                        let Some(command) = state.trade_assistant.build_macro_command(entry_id, kind)
                        else {
                            continue;
                        };
                        let tx = cmd_tx.clone();
                        let label = kind.label();
                        tokio::spawn(async move {
                            let res = tokio::task::spawn_blocking(move || {
                                send_chat_command_to_game(&command)
                            })
                            .await;
                            let msg = match res {
                                Ok(Ok(true)) => format!("Sent {label} macro to PoE 2 chat."),
                                Ok(Ok(false)) => {
                                    format!("Copied {label} command (PoE 2 not running).")
                                }
                                Ok(Err(err)) => format!("{label} macro failed: {err}"),
                                Err(err) => format!("{label} worker panicked: {err}"),
                            };
                            let _ = tx.send(AppCommand::TradeStatusUpdated(msg));
                        });
                    }
                    AppCommand::TradeDismiss(id) => {
                        state.trade_assistant.dismiss(id);
                        push_trade_assistant_to_ui(&weak_window, state.trade_assistant.snapshot());
                    }
                    AppCommand::TradeClearAll => {
                        state.trade_assistant.clear_all();
                        push_trade_assistant_to_ui(&weak_window, state.trade_assistant.snapshot());
                    }
                    AppCommand::TradeSelectFilter(idx) => {
                        state.trade_assistant.select_filter(idx);
                        push_trade_assistant_to_ui(&weak_window, state.trade_assistant.snapshot());
                    }
                    AppCommand::TradeStatusUpdated(msg) => {
                        state.trade_assistant.set_status_text(msg);
                        push_trade_assistant_to_ui(&weak_window, state.trade_assistant.snapshot());
                    }
                    AppCommand::SettingsLeagueEdited(text) => {
                        state.settings_tab.league = text;
                        state.settings_tab.status_text.clear();
                    }
                    AppCommand::SettingsToggleLocale => {
                        state.settings_tab.locale = match state.settings_tab.locale {
                            Locale::Ru => Locale::En,
                            Locale::En => Locale::Ru,
                        };
                        push_settings_to_ui(&weak_window, state.settings_tab.snapshot(false));
                    }
                    AppCommand::SettingsSelectTheme(idx) => {
                        state.settings_tab.theme = UiTheme::from_index(idx);
                        state.config.theme = state.settings_tab.theme;
                        if let Err(err) = config::save_at(&state.config_path, &state.config) {
                            warn!(error = %err, "Failed to persist selected UI theme");
                        }
                        push_settings_to_ui(&weak_window, state.settings_tab.snapshot(false));
                    }
                    AppCommand::SettingsToggleFollowFocus => {
                        state.settings_tab.follow_game_focus = !state.settings_tab.follow_game_focus;
                        push_settings_to_ui(&weak_window, state.settings_tab.snapshot(false));
                    }
                    AppCommand::SettingsToggleClickThroughStart => {
                        state.settings_tab.click_through_on_start =
                            !state.settings_tab.click_through_on_start;
                        push_settings_to_ui(&weak_window, state.settings_tab.snapshot(false));
                    }
                    AppCommand::SettingsToggleShowStartup => {
                        state.settings_tab.show_on_startup = !state.settings_tab.show_on_startup;
                        push_settings_to_ui(&weak_window, state.settings_tab.snapshot(false));
                    }
                    AppCommand::SettingsToggleAutoUpdate => {
                        state.settings_tab.check_updates_on_startup =
                            !state.settings_tab.check_updates_on_startup;
                        push_settings_to_ui(&weak_window, state.settings_tab.snapshot(false));
                    }
                    AppCommand::SettingsToggleAutoSearch => {
                        state.settings_tab.auto_search_trade =
                            !state.settings_tab.auto_search_trade;
                        push_settings_to_ui(&weak_window, state.settings_tab.snapshot(false));
                    }
                    AppCommand::SettingsClientLogEdited(path) => {
                        state.settings_tab.client_log_path = path;
                        state.settings_tab.status_text.clear();
                    }
                    AppCommand::SettingsAutoDetectLog => {
                        if let Some(found) = detect_client_log_path() {
                            state.settings_tab.client_log_path = found.display().to_string();
                            state.settings_tab.status_text = format!(
                                "Detected Client.txt at {} (click Save & Apply).",
                                found.display()
                            );
                        } else {
                            state.settings_tab.status_text =
                                "Could not auto-detect Client.txt path.".to_owned();
                        }
                        push_settings_to_ui(&weak_window, state.settings_tab.snapshot(true));
                    }
                    AppCommand::SettingsHkToggleEdited(val) => {
                        state.settings_tab.hk_toggle = val;
                    }
                    AppCommand::SettingsHkClickThroughEdited(val) => {
                        state.settings_tab.hk_clickthrough = val;
                    }
                    AppCommand::SettingsHkPriceCheckEdited(val) => {
                        state.settings_tab.hk_pricecheck = val;
                    }
                    AppCommand::SettingsHkRegexEdited(val) => {
                        state.settings_tab.hk_regex = val;
                    }
                    AppCommand::SettingsSave => {
                        match state.settings_tab.build_validated_config(&state.config) {
                            Ok(new_cfg) => {
                                let league_changed = new_cfg.league != state.config.league;
                                let locale_changed = new_cfg.locale != state.config.locale;
                                let log_changed =
                                    new_cfg.client_log_path != state.config.client_log_path;
                                let hotkeys_changed = new_cfg.hotkeys != state.config.hotkeys;

                                match config::save_at(&state.config_path, &new_cfg) {
                                    Ok(()) => {
                                        state.config = new_cfg.clone();
                                        state.settings_tab.status_text = format!(
                                            "Saved & applied settings to {}",
                                            state.config_path.display()
                                        );
                                    }
                                    Err(err) => {
                                        state.config = new_cfg.clone();
                                        state.settings_tab.status_text =
                                            format!("Applied in memory (save failed: {err})");
                                    }
                                }

                                state.trade_assistant.set_locale(new_cfg.locale);
                                if locale_changed {
                                    spawn_dictionary_load(
                                        &state.trade_client,
                                        new_cfg.locale,
                                        &cmd_tx,
                                        false,
                                    );
                                }
                                if league_changed {
                                    if let Ok(mut guard) = state.active_league.write() {
                                        *guard = new_cfg.league.clone();
                                    }
                                    state.ninja_status =
                                        format!("poe.ninja ({}): refreshing...", new_cfg.league);
                                    push_trade_status_to_ui(
                                        &weak_window,
                                        new_cfg.league.clone(),
                                        state.trade_data_status.clone(),
                                        state.ninja_status.clone(),
                                    );
                                    spawn_ninja_refresh_once(
                                        &state.trade_client,
                                        new_cfg.league.clone(),
                                        true,
                                        &cmd_tx,
                                    );
                                }
                                if log_changed {
                                    restart_log_watcher(&mut state, &cmd_tx);
                                }
                                if !new_cfg.overlay.follow_game_focus
                                    && state.suppressed_by_focus
                                    && state.user_visible
                                {
                                    state.suppressed_by_focus = false;
                                    state.actually_visible = true;
                                }

                                let weak = weak_window.clone();
                                let handle = Arc::clone(&shared_handle);
                                let click_through = state.click_through;
                                let actually_visible = state.actually_visible;
                                let tx_rebind = cmd_tx.clone();
                                let snap = state.settings_tab.snapshot(true);
                                let trade_snap = state.trade_assistant.snapshot();
                                let _ = slint::invoke_from_event_loop(move || {
                                    if hotkeys_changed {
                                        let bindings = make_hotkey_bindings(&new_cfg);
                                        MAIN_HOTKEYS.with(|slot| {
                                            if let Some(ref mut hk) = *slot.borrow_mut() {
                                                hk.rebind(&bindings);
                                                install_hotkey_handler(hk, tx_rebind);
                                                if let Some(win) = weak.upgrade() {
                                                    apply_hotkey_statuses_on_ui(
                                                        &win,
                                                        &new_cfg,
                                                        hk.statuses(),
                                                    );
                                                }
                                            }
                                        });
                                    }
                                    MAIN_TRAY.with(|slot| {
                                        if let Some(tray) = slot.borrow().as_ref() {
                                            tray.set_follow_focus_checked(
                                                new_cfg.overlay.follow_game_focus,
                                            );
                                        }
                                    });
                                    if let Some(win) = weak.upgrade() {
                                        win.set_follow_game_focus(new_cfg.overlay.follow_game_focus);
                                        win.set_league_text(new_cfg.league.into());
                                        snap.apply_to(&win);
                                        trade_snap.apply_to(&win);
                                        if actually_visible {
                                            set_window_visibility_on_ui(
                                                &win,
                                                &handle,
                                                true,
                                                click_through,
                                            );
                                        }
                                    }
                                });
                            }
                            Err(err) => {
                                state.settings_tab.status_text = err;
                                push_settings_to_ui(
                                    &weak_window,
                                    state.settings_tab.snapshot(false),
                                );
                            }
                        }
                    }
                    AppCommand::CheckUpdates => {
                        if !state.settings_tab.update_busy {
                            state.settings_tab.update_busy = true;
                            state.settings_tab.update_status =
                                "Checking GitHub Releases...".to_owned();
                            push_settings_to_ui(&weak_window, state.settings_tab.snapshot(false));
                            spawn_update_check(state.user_agent.clone(), &cmd_tx);
                        }
                    }
                    AppCommand::UpdateCheckFinished(res) => {
                        match res {
                            Ok(outcome) => state.settings_tab.apply_update_outcome(outcome),
                            Err(err) => {
                                state.settings_tab.update_busy = false;
                                state.settings_tab.update_status =
                                    format!("Update check failed: {err}");
                            }
                        }
                        push_settings_to_ui(&weak_window, state.settings_tab.snapshot(false));
                    }
                    AppCommand::DownloadUpdate => {
                        if let (Some(url), Some(name)) = (
                            state.settings_tab.download_url.clone(),
                            state.settings_tab.download_asset_name.clone(),
                        ) && !state.settings_tab.update_busy
                        {
                            state.settings_tab.update_busy = true;
                            state.settings_tab.update_status = format!("Downloading {name}...");
                            push_settings_to_ui(&weak_window, state.settings_tab.snapshot(false));

                            let updates_dir = state.app_dir.join("updates");
                            let ua = state.user_agent.clone();
                            let tx = cmd_tx.clone();
                            tokio::spawn(async move {
                                let res =
                                    updater::download_release_asset(&url, &name, &updates_dir, &ua)
                                        .await;
                                let _ = tx.send(AppCommand::UpdateDownloadFinished(res));
                            });
                        }
                    }
                    AppCommand::UpdateDownloadFinished(res) => {
                        state.settings_tab.update_busy = false;
                        match res {
                            Ok(path) => {
                                state.settings_tab.update_status =
                                    format!("Downloaded to {}", path.display());
                                if let Some(parent) = path.parent() {
                                    let _ = webbrowser::open(&parent.display().to_string());
                                }
                            }
                            Err(err) => {
                                state.settings_tab.update_status = format!("Download failed: {err}");
                            }
                        }
                        push_settings_to_ui(&weak_window, state.settings_tab.snapshot(false));
                    }
                    AppCommand::OpenReleasesPage => {
                        let url = state.settings_tab.release_url.clone();
                        if let Err(err) = webbrowser::open(&url) {
                            state.settings_tab.status_text =
                                format!("Failed opening releases URL: {err}");
                            push_settings_to_ui(&weak_window, state.settings_tab.snapshot(false));
                        }
                    }
                    AppCommand::Quit => {
                        if let Some(task) = state.active_search_task.take() {
                            task.abort();
                        }
                        state.log_watcher = None;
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
                if state.actually_visible {
                    push_rate_limit_to_ui(
                        &weak_window,
                        state.trade_client.rate_limiter().status_summary(),
                    );
                }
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
    let hotkey_bindings = make_hotkey_bindings(&loaded.config);
    let initial_statuses = match OverlayHotkeys::new(&hotkey_bindings) {
        Ok(hk) => {
            install_hotkey_handler(&hk, cmd_tx.clone());
            let st = hk.statuses().to_vec();
            MAIN_HOTKEYS.with(|slot| {
                *slot.borrow_mut() = Some(hk);
            });
            st
        }
        Err(err) => {
            warn!(error = %err, "Failed to initialize global hotkey manager");
            Vec::new()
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
    window.set_app_version(env!("CARGO_PKG_VERSION").into());
    window.set_click_through(loaded.config.overlay.click_through_on_start);
    window.set_follow_game_focus(loaded.config.overlay.follow_game_focus);
    apply_hotkey_statuses_on_ui(&window, &loaded.config, &initial_statuses);
    window.set_config_path_text(loaded.path.display().to_string().into());
    window.set_config_warning_text(loaded.warning.clone().unwrap_or_default().into());
    window.set_league_text(loaded.config.league.clone().into());
    window.set_active_price_currency(loaded.config.price_currency.to_index());
    window.set_active_price_currency_label(loaded.config.price_currency.label().into());
    window.set_trade_data_status_text("Trade2 dictionaries: loading...".into());
    window.set_ninja_status_text("poe.ninja/poe2: syncing...".into());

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
        window.on_cycle_league_requested(move || {
            let _ = tx.send(AppCommand::CycleLeague);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_select_profile_requested(move |idx| {
            let _ = tx.send(AppCommand::SelectProfile(idx));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_select_price_currency_requested(move |idx| {
            let _ = tx.send(AppCommand::SelectPriceCurrency(idx));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_toggle_prop_filter_requested(move |key| {
            let _ = tx.send(AppCommand::TogglePropFilter(key.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_toggle_mod_filter_requested(move |idx| {
            let _ = tx.send(AppCommand::ToggleModFilter(idx));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_nudge_mod_min_requested(move |idx, delta| {
            let _ = tx.send(AppCommand::NudgeModMin(idx, delta));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_edit_mod_min_requested(move |idx, text| {
            let _ = tx.send(AppCommand::EditModMin(idx, text.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_edit_mod_max_requested(move |idx, text| {
            let _ = tx.send(AppCommand::EditModMax(idx, text.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_search_trade_requested(move || {
            let _ = tx.send(AppCommand::SearchTrade);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_open_trade_browser_requested(move || {
            let _ = tx.send(AppCommand::OpenTradeBrowser);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_inspect_listing_requested(move |idx| {
            let _ = tx.send(AppCommand::InspectListing(idx));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_close_listing_preview_requested(move || {
            let _ = tx.send(AppCommand::CloseListingPreview);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_load_more_listings_requested(move || {
            let _ = tx.send(AppCommand::LoadMoreListings);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_select_category_requested(move |idx| {
            let _ = tx.send(AppCommand::RegexSelectCategory(idx));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_toggle_locale_requested(move || {
            let _ = tx.send(AppCommand::RegexToggleLocale);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_select_logic_requested(move |idx| {
            let _ = tx.send(AppCommand::RegexSelectLogic(idx));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_toggle_yofication_requested(move || {
            let _ = tx.send(AppCommand::RegexToggleYofication);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_select_affix_filter_requested(move |idx| {
            let _ = tx.send(AppCommand::RegexSelectAffixFilter(idx));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_search_edited(move |q| {
            let _ = tx.send(AppCommand::RegexSearchChanged(q.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_set_row_state_requested(move |id, st| {
            let _ = tx.send(AppCommand::RegexSetRowState(id.to_string(), st));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_edit_min_requested(move |id, val| {
            let _ = tx.send(AppCommand::RegexEditMin(id.to_string(), val.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_edit_max_requested(move |id, val| {
            let _ = tx.send(AppCommand::RegexEditMax(id.to_string(), val.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_ws_tier_requested(move |tier| {
            let _ = tx.send(AppCommand::RegexWsTier(tier));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_ws_rarity_requested(move |rarity| {
            let _ = tx.send(AppCommand::RegexWsRarity(rarity));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_ws_corrupted_requested(move |corrupted| {
            let _ = tx.send(AppCommand::RegexWsCorrupted(corrupted));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_ws_delirious_requested(move || {
            let _ = tx.send(AppCommand::RegexWsDelirious);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_select_part_requested(move |idx| {
            let _ = tx.send(AppCommand::RegexSelectPart(idx));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_clear_requested(move || {
            let _ = tx.send(AppCommand::RegexClear);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_copy_requested(move || {
            let _ = tx.send(AppCommand::RegexCopy);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_paste_game_requested(move || {
            let _ = tx.send(AppCommand::RegexPasteGame);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_save_preset_requested(move || {
            let _ = tx.send(AppCommand::RegexSavePreset);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_apply_preset_requested(move |id| {
            let _ = tx.send(AppCommand::RegexApplyPreset(id.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_regex_delete_preset_requested(move |id| {
            let _ = tx.send(AppCommand::RegexDeletePreset(id.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_craft_cycle_pool_requested(move |delta| {
            let _ = tx.send(AppCommand::CraftCyclePool(delta));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_craft_use_item_requested(move || {
            let _ = tx.send(AppCommand::CraftUseItem);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_craft_toggle_locale_requested(move || {
            let _ = tx.send(AppCommand::CraftToggleLocale);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_craft_toggle_ilvl_filter_requested(move || {
            let _ = tx.send(AppCommand::CraftToggleIlvlFilter);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_craft_select_source_requested(move |idx| {
            let _ = tx.send(AppCommand::CraftSelectSource(idx));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_craft_toggle_hide_blocked_requested(move || {
            let _ = tx.send(AppCommand::CraftToggleHideBlocked);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_craft_select_tag_requested(move |tag| {
            let _ = tx.send(AppCommand::CraftSelectTag(tag.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_craft_search_edited(move |q| {
            let _ = tx.send(AppCommand::CraftSearchChanged(q.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_craft_toggle_expand_requested(move |key| {
            let _ = tx.send(AppCommand::CraftToggleExpand(key.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_craft_add_to_regex_requested(move |pat, lbl| {
            let _ = tx.send(AppCommand::CraftAddToRegex {
                regex_fragment: pat.to_string(),
                label: lbl.to_string(),
            });
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_craft_open_poe2db_requested(move || {
            let _ = tx.send(AppCommand::CraftOpenPoe2db);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_trade_macro_requested(move |id, key| {
            let _ = tx.send(AppCommand::TradeRunMacro {
                entry_id: id,
                action_key: key.to_string(),
            });
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_trade_dismiss_requested(move |id| {
            let _ = tx.send(AppCommand::TradeDismiss(id));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_trade_clear_all_requested(move || {
            let _ = tx.send(AppCommand::TradeClearAll);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_trade_select_filter_requested(move |idx| {
            let _ = tx.send(AppCommand::TradeSelectFilter(idx));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_league_edited(move |txt| {
            let _ = tx.send(AppCommand::SettingsLeagueEdited(txt.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_toggle_locale_requested(move || {
            let _ = tx.send(AppCommand::SettingsToggleLocale);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_select_theme_requested(move |idx| {
            let _ = tx.send(AppCommand::SettingsSelectTheme(idx));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_toggle_follow_focus_requested(move || {
            let _ = tx.send(AppCommand::SettingsToggleFollowFocus);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_toggle_clickthrough_start_requested(move || {
            let _ = tx.send(AppCommand::SettingsToggleClickThroughStart);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_toggle_show_startup_requested(move || {
            let _ = tx.send(AppCommand::SettingsToggleShowStartup);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_toggle_auto_update_requested(move || {
            let _ = tx.send(AppCommand::SettingsToggleAutoUpdate);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_toggle_auto_search_requested(move || {
            let _ = tx.send(AppCommand::SettingsToggleAutoSearch);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_client_log_edited(move |txt| {
            let _ = tx.send(AppCommand::SettingsClientLogEdited(txt.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_auto_detect_log_requested(move || {
            let _ = tx.send(AppCommand::SettingsAutoDetectLog);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_hk_toggle_edited(move |txt| {
            let _ = tx.send(AppCommand::SettingsHkToggleEdited(txt.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_hk_clickthrough_edited(move |txt| {
            let _ = tx.send(AppCommand::SettingsHkClickThroughEdited(txt.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_hk_pricecheck_edited(move |txt| {
            let _ = tx.send(AppCommand::SettingsHkPriceCheckEdited(txt.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_hk_regex_edited(move |txt| {
            let _ = tx.send(AppCommand::SettingsHkRegexEdited(txt.to_string()));
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_settings_save_requested(move || {
            let _ = tx.send(AppCommand::SettingsSave);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_check_updates_requested(move || {
            let _ = tx.send(AppCommand::CheckUpdates);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_download_update_requested(move || {
            let _ = tx.send(AppCommand::DownloadUpdate);
        });
    }
    {
        let tx = cmd_tx.clone();
        window.on_open_releases_requested(move || {
            let _ = tx.send(AppCommand::OpenReleasesPage);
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

    let cache_dir = config::app_data_dir().join("cache");
    let user_agent = format!(
        "PoQoL/{} (https://github.com/MixailStormRage/POQOL)",
        env!("CARGO_PKG_VERSION")
    );
    let trade_client = Arc::new(
        TradeClient::new(cache_dir, user_agent.clone()).context("failed to build TradeClient")?,
    );
    let initial_rl = trade_client.rate_limiter().status_summary();
    window.set_trade_in_cooldown(initial_rl.cooldown_secs > 0);
    window.set_trade_quota_text(initial_rl.summary.into());
    let active_league = Arc::new(std::sync::RwLock::new(loaded.config.league.clone()));

    let app_dir = config::app_data_dir();
    let regex_tab = regex_tab::RegexTabState::new(
        loaded.config.locale,
        &app_dir,
        app_dir.join("regex_presets.json"),
    );
    regex_tab.apply_to(&window, true);

    let mods_tab = mods_tab::ModsTabState::new(loaded.config.locale, &app_dir.join("mods"));
    mods_tab.apply_to(&window);

    let trade_assistant = trade_assistant::TradeAssistantState::new(loaded.config.locale);
    trade_assistant.apply_to(&window);

    let settings_tab =
        settings_tab::SettingsTabState::from_config(&loaded.config, detect_client_log_path());
    settings_tab.apply_to(&window, true);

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
        trade_client,
        active_league,
        trade_data_status: "Trade2 dictionaries: loading...".to_owned(),
        ninja_status: "poe.ninja/poe2: syncing...".to_owned(),
        session: None,
        active_search_task: None,
        regex_tab,
        mods_tab,
        trade_assistant,
        settings_tab,
        log_watcher: None,
        user_agent,
        app_dir,
    };

    let orchestrator_handle = runtime.spawn(run_orchestrator(
        cmd_tx.clone(),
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
    MAIN_HOTKEYS.with(|slot| {
        *slot.borrow_mut() = None;
    });

    loop_result
}
