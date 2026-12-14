//! Trade Assistant state (`Client.txt` whispers, area arrival status, and 1-click chat macros).

use core_types::Locale;
use log_watcher::{LogEvent, TradeDirection};
use slint::{ModelRc, VecModel};

use crate::{AppWindow, TradeWhisperRow};

const MAX_TRADE_ENTRIES: usize = 40;

/// Supported single-action Trade Assistant chat macros (1 click = 1 message).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradeMacroKind {
    Invite,
    TradeWith,
    Wait,
    Thanks,
    Sold,
    Kick,
}

impl TradeMacroKind {
    /// Parses a UI action key sent from Slint buttons.
    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "invite" | "inv" => Some(Self::Invite),
            "trade" | "tradewith" | "trd" => Some(Self::TradeWith),
            "wait" => Some(Self::Wait),
            "thanks" | "ty" => Some(Self::Thanks),
            "sold" => Some(Self::Sold),
            "kick" => Some(Self::Kick),
            _ => None,
        }
    }

    /// Concise action label for status notifications.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Invite => "Invite",
            Self::TradeWith => "Trade",
            Self::Wait => "Wait",
            Self::Thanks => "Thanks",
            Self::Sold => "Sold",
            Self::Kick => "Kick",
        }
    }
}

/// Active whisper tracked in the Trade Assistant queue.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeEntry {
    pub id: i32,
    pub direction: TradeDirection,
    pub timestamp: String,
    pub player: String,
    pub item_name: String,
    pub price: String,
    pub league: String,
    pub stash_hint: String,
    pub player_in_area: bool,
}

#[derive(Debug, Clone)]
struct TradeRowData {
    id: i32,
    incoming: bool,
    timestamp: String,
    player: String,
    item_text: String,
    price_text: String,
    stash_text: String,
    in_area: bool,
}

/// Owned snapshot passed into `slint::invoke_from_event_loop` for Tab 4 & the Mini-Widget.
#[derive(Debug, Clone)]
pub struct TradeUiSnapshot {
    active_trade_count: i32,
    mini_trade_visible: bool,
    mini_trade_id: i32,
    mini_trade_incoming: bool,
    mini_trade_player: String,
    mini_trade_summary: String,
    mini_trade_in_area: bool,
    watcher_status_text: String,
    current_zone_text: String,
    filter: i32,
    status_text: String,
    entries: Vec<TradeRowData>,
}

impl TradeUiSnapshot {
    /// Applies this snapshot onto `win` on the Slint UI thread.
    pub fn apply_to(self, win: &AppWindow) {
        win.set_active_trade_count(self.active_trade_count);
        win.set_mini_trade_visible(self.mini_trade_visible);
        win.set_mini_trade_id(self.mini_trade_id);
        win.set_mini_trade_incoming(self.mini_trade_incoming);
        win.set_mini_trade_player(self.mini_trade_player.into());
        win.set_mini_trade_summary(self.mini_trade_summary.into());
        win.set_mini_trade_in_area(self.mini_trade_in_area);

        win.set_trade_watcher_status_text(self.watcher_status_text.into());
        win.set_trade_zone_text(self.current_zone_text.into());
        win.set_trade_assistant_filter(self.filter);
        win.set_trade_assistant_status_text(self.status_text.into());

        let rows: Vec<TradeWhisperRow> = self
            .entries
            .into_iter()
            .map(|r| TradeWhisperRow {
                id: r.id,
                incoming: r.incoming,
                timestamp: r.timestamp.into(),
                player: r.player.into(),
                item_text: r.item_text.into(),
                price_text: r.price_text.into(),
                stash_text: r.stash_text.into(),
                in_area: r.in_area,
            })
            .collect();
        win.set_trade_assistant_rows(ModelRc::new(VecModel::from(rows)));
    }
}

/// Manages active `Client.txt` trade whispers, zone tracking, and chat macro generation.
#[derive(Debug)]
pub struct TradeAssistantState {
    next_id: i32,
    locale: Locale,
    entries: Vec<TradeEntry>,
    filter: i32, // 0=All, 1=Incoming, 2=Outgoing
    current_zone: String,
    watcher_status: String,
    status_text: String,
}

impl TradeAssistantState {
    /// Initializes an empty Trade Assistant state.
    #[must_use]
    pub fn new(locale: Locale) -> Self {
        Self {
            next_id: 1,
            locale,
            entries: Vec::new(),
            filter: 0,
            current_zone: "Unknown".to_owned(),
            watcher_status: "Client.txt: initializing...".to_owned(),
            status_text: String::new(),
        }
    }

    pub fn set_locale(&mut self, locale: Locale) {
        self.locale = locale;
    }

    pub fn set_watcher_status(&mut self, status: String) {
        self.watcher_status = status;
    }

    pub fn set_status_text(&mut self, status: String) {
        self.status_text = status;
    }

    pub fn select_filter(&mut self, idx: i32) {
        self.filter = idx.clamp(0, 2);
    }

    pub fn dismiss(&mut self, id: i32) {
        self.entries.retain(|e| e.id != id);
    }

    pub fn clear_all(&mut self) {
        self.entries.clear();
        self.status_text = "Cleared trade whisper queue.".to_owned();
    }

    /// Processes a newly tailed `Client.txt` event; returns `true` if Trade Assistant UI changed.
    pub fn push_log_event(&mut self, event: LogEvent) -> bool {
        match event {
            LogEvent::TradeWhisper(w) => {
                let id = self.next_id;
                self.next_id = self.next_id.saturating_add(1);
                let stash_hint = match (w.stash_tab, w.stash_pos) {
                    (Some(tab), Some((x, y))) => format!("{tab} ({x}, {y})"),
                    (Some(tab), None) => tab,
                    _ => String::new(),
                };
                self.entries.insert(
                    0,
                    TradeEntry {
                        id,
                        direction: w.direction,
                        timestamp: w.timestamp,
                        player: w.player,
                        item_name: w.item_name,
                        price: w.price,
                        league: w.league,
                        stash_hint,
                        player_in_area: false,
                    },
                );
                if self.entries.len() > MAX_TRADE_ENTRIES {
                    self.entries.truncate(MAX_TRADE_ENTRIES);
                }
                true
            }
            LogEvent::PlayerJoinedArea { player } => {
                let mut changed = false;
                for e in &mut self.entries {
                    if e.player == player && !e.player_in_area {
                        e.player_in_area = true;
                        changed = true;
                    }
                }
                changed
            }
            LogEvent::PlayerLeftArea { player } => {
                let mut changed = false;
                for e in &mut self.entries {
                    if e.player == player && e.player_in_area {
                        e.player_in_area = false;
                        changed = true;
                    }
                }
                changed
            }
            LogEvent::ZoneChanged { area } => {
                self.current_zone = area;
                for e in &mut self.entries {
                    e.player_in_area = false;
                }
                true
            }
            LogEvent::AfkStatusChanged { afk } => {
                self.status_text = if afk {
                    "Game reported AFK mode ON.".to_owned()
                } else {
                    "Game reported AFK mode OFF.".to_owned()
                };
                true
            }
        }
    }

    /// Builds a single localized chat line (`1 click = 1 message`) for entry `id`.
    #[must_use]
    pub fn build_macro_command(&self, id: i32, kind: TradeMacroKind) -> Option<String> {
        let entry = self.entries.iter().find(|e| e.id == id)?;
        let cmd = match (kind, self.locale) {
            (TradeMacroKind::Invite, _) => format!("/invite {}", entry.player),
            (TradeMacroKind::TradeWith, _) => format!("/tradewith {}", entry.player),
            (TradeMacroKind::Kick, _) => format!("/kick {}", entry.player),
            (TradeMacroKind::Wait, Locale::Ru) => {
                format!("@{} минутку, пожалуйста, сейчас закончу.", entry.player)
            }
            (TradeMacroKind::Wait, Locale::En) => {
                format!("@{} 1 min please, finishing activity.", entry.player)
            }
            (TradeMacroKind::Thanks, Locale::Ru) => {
                format!("@{} спасибо за сделку!", entry.player)
            }
            (TradeMacroKind::Thanks, Locale::En) => {
                format!("@{} thanks for the trade!", entry.player)
            }
            (TradeMacroKind::Sold, Locale::Ru) => {
                format!(
                    "@{} извините, предмет \"{}\" уже продан.",
                    entry.player, entry.item_name
                )
            }
            (TradeMacroKind::Sold, Locale::En) => {
                format!(
                    "@{} sorry, \"{}\" has already been sold.",
                    entry.player, entry.item_name
                )
            }
        };
        Some(cmd)
    }

    /// Builds an owned UI snapshot for both the pinned mini-widget and Tab 4.
    #[must_use]
    pub fn snapshot(&self) -> TradeUiSnapshot {
        let mini = self
            .entries
            .iter()
            .find(|e| e.direction == TradeDirection::Incoming)
            .or_else(|| self.entries.first());

        let (mini_visible, mini_id, mini_incoming, mini_player, mini_summary, mini_in_area) =
            match mini {
                Some(e) => {
                    let summary = if e.stash_hint.is_empty() {
                        format!("{} — {}", e.item_name, e.price)
                    } else {
                        format!("{} — {} · {}", e.item_name, e.price, e.stash_hint)
                    };
                    (
                        true,
                        e.id,
                        e.direction == TradeDirection::Incoming,
                        e.player.clone(),
                        summary,
                        e.player_in_area,
                    )
                }
                None => (false, 0, true, String::new(), String::new(), false),
            };

        let entries: Vec<TradeRowData> = self
            .entries
            .iter()
            .filter(|e| match self.filter {
                1 => e.direction == TradeDirection::Incoming,
                2 => e.direction == TradeDirection::Outgoing,
                _ => true,
            })
            .map(|e| TradeRowData {
                id: e.id,
                incoming: e.direction == TradeDirection::Incoming,
                timestamp: e.timestamp.clone(),
                player: e.player.clone(),
                item_text: e.item_name.clone(),
                price_text: e.price.clone(),
                stash_text: e.stash_hint.clone(),
                in_area: e.player_in_area,
            })
            .collect();

        TradeUiSnapshot {
            active_trade_count: self.entries.len() as i32,
            mini_trade_visible: mini_visible,
            mini_trade_id: mini_id,
            mini_trade_incoming: mini_incoming,
            mini_trade_player: mini_player,
            mini_trade_summary: mini_summary,
            mini_trade_in_area: mini_in_area,
            watcher_status_text: self.watcher_status.clone(),
            current_zone_text: format!("Zone: {}", self.current_zone),
            filter: self.filter,
            status_text: self.status_text.clone(),
            entries,
        }
    }

    /// Applies initial snapshot onto `win` at startup.
    pub fn apply_to(&self, win: &AppWindow) {
        self.snapshot().apply_to(win);
    }
}

#[cfg(test)]
mod tests {
    use log_watcher::TradeWhisper;

    use super::*;

    fn sample_whisper(dir: TradeDirection, player: &str, item: &str) -> LogEvent {
        LogEvent::TradeWhisper(TradeWhisper {
            timestamp: "19:00:00".to_owned(),
            direction: dir,
            player: player.to_owned(),
            item_name: item.to_owned(),
            price: "5 divine".to_owned(),
            league: "Standard".to_owned(),
            stash_tab: Some("Sell".to_owned()),
            stash_pos: Some((2, 8)),
            raw_message: String::new(),
        })
    }

    #[test]
    fn tracks_whispers_area_presence_filters_and_localized_macros() {
        let mut st = TradeAssistantState::new(Locale::Ru);
        assert!(st.push_log_event(sample_whisper(
            TradeDirection::Incoming,
            "BuyerOne",
            "Headhunter"
        )));
        assert!(st.push_log_event(sample_whisper(
            TradeDirection::Outgoing,
            "SellerTwo",
            "Divinity"
        )));

        let snap = st.snapshot();
        assert_eq!(snap.active_trade_count, 2);
        assert!(snap.mini_trade_visible);
        // Mini widget prioritizes incoming trades when present
        assert_eq!(snap.mini_trade_player, "BuyerOne");
        assert!(!snap.mini_trade_in_area);

        // Player joins hideout -> in_area becomes true
        assert!(st.push_log_event(LogEvent::PlayerJoinedArea {
            player: "BuyerOne".to_owned()
        }));
        assert!(st.snapshot().mini_trade_in_area);

        // Macros respect localization and 1 click = 1 action
        assert_eq!(
            st.build_macro_command(1, TradeMacroKind::Invite).as_deref(),
            Some("/invite BuyerOne")
        );
        assert!(
            st.build_macro_command(1, TradeMacroKind::Thanks)
                .unwrap()
                .contains("спасибо")
        );

        st.set_locale(Locale::En);
        assert!(
            st.build_macro_command(1, TradeMacroKind::Sold)
                .unwrap()
                .contains("sold")
        );

        // Filter Outgoing only
        st.select_filter(2);
        let out_snap = st.snapshot();
        assert_eq!(out_snap.entries.len(), 1);
        assert_eq!(out_snap.entries[0].player, "SellerTwo");

        st.dismiss(1);
        assert_eq!(st.snapshot().active_trade_count, 1);
    }
}
