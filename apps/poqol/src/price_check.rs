use std::rc::Rc;

use core_types::{
    Item, ItemCategory, ItemQueryFilters, ItemRarity, ListedItemDetails, ListingStatus, Locale,
    ModKind, NinjaPrice, PriceCurrencyFilter, PriceListing, ResolvedStatFilter, SearchProfile,
    StatMod, TradeSearchOutcome,
};
use serde_json::Value;
use slint::{Color, ModelRc, VecModel};
use trade_client::data_cache::TradeDictionaries;
use trade_client::poe_ninja::NinjaSnapshot;
use trade_client::query_builder::{
    build_browser_trade_url, build_filters_for_profile, build_trade_query_json,
    suggest_default_profile,
};
use trade_client::{compute_median_summary, group_consecutive_listings};

use crate::{AppWindow, ListedItemModLine, PriceModFilterRow, TradeListingRow};

/// Interactive Price Check session state for a single inspected Path of Exile 2 item.
#[derive(Debug, Clone)]
pub struct PriceCheckSession {
    pub item: Item,
    pub filters: ItemQueryFilters,
    pub stat_filters: Vec<ResolvedStatFilter>,
    pub ninja_price: Option<NinjaPrice>,
    pub last_query_json: Value,
    pub query_dirty: bool,
    pub last_outcome: Option<TradeSearchOutcome>,
    pub inspected_listing_idx: Option<usize>,
    pub loading_more: bool,
    pub trade_status: String,
    pub trade_error: Option<String>,
    pub trade_loading: bool,
    pub search_generation: u64,
}

impl PriceCheckSession {
    /// Creates a new interactive price-check session from a parsed [`Item`],
    /// choosing its default search profile and resolving initial stats + `poe.ninja` price.
    #[must_use]
    pub fn new_from_item(
        item: Item,
        league: &str,
        price_currency: PriceCurrencyFilter,
        dicts: &TradeDictionaries,
        ninja: &NinjaSnapshot,
    ) -> Self {
        let profile = suggest_default_profile(&item);
        let (mut filters, stat_filters) = build_filters_for_profile(&item, profile, league, dicts);
        filters.price_currency = price_currency;
        let ninja_price = ninja.lookup_item(&item, dicts);
        let last_query_json = build_trade_query_json(&item, &filters, &stat_filters);

        let mut session = Self {
            item,
            filters,
            stat_filters,
            ninja_price,
            last_query_json,
            query_dirty: true,
            last_outcome: None,
            inspected_listing_idx: None,
            loading_more: false,
            trade_status: String::new(),
            trade_error: None,
            trade_loading: false,
            search_generation: 0,
        };

        if !session.should_auto_search_trade() {
            session.trade_status =
                "Instant poe.ninja price ready. Click Search Trade for live Trade2 listings."
                    .to_owned();
        } else {
            session.trade_status = "Ready to search Trade2.".to_owned();
        }

        session
    }

    /// Returns `false` when `poe.ninja` already has a live market price for a stackable exchange item
    /// (currency, runes, soul cores, omens, essences, catalysts, emotions, fragments, uncut gems),
    /// conserving Trade2 API rate limits. Uniques, equipment, jewels, waystones, tablets, and relics
    /// always return `true`.
    #[must_use]
    pub fn should_auto_search_trade(&self) -> bool {
        let has_ninja = self
            .ninja_price
            .as_ref()
            .is_some_and(|price| price.has_market_data);

        !(has_ninja && is_stackable_exchange_category(self.item.category))
    }

    /// Switches the active [`SearchProfile`] and rebuilds filters, mod selection, and Trade2 JSON.
    pub fn switch_profile(&mut self, profile: SearchProfile, dicts: &TradeDictionaries) {
        let price_currency = self.filters.price_currency;
        let (mut filters, stat_filters) =
            build_filters_for_profile(&self.item, profile, &self.filters.league, dicts);
        filters.price_currency = price_currency;
        self.filters = filters;
        self.stat_filters = stat_filters;
        self.inspected_listing_idx = None;
        self.rebuild_query();
    }

    /// Updates the buyout currency equivalent filter and rebuilds Trade2 query JSON.
    pub fn set_price_currency(&mut self, currency: PriceCurrencyFilter) -> bool {
        if self.filters.price_currency == currency {
            return false;
        }
        self.filters.price_currency = currency;
        self.inspected_listing_idx = None;
        self.trade_error = None;
        self.trade_status = format!(
            "Price equivalent: {}. Click Search Trade to query.",
            currency.label()
        );
        self.rebuild_query();
        true
    }

    /// Toggles selection of listing `index` in the floating comparison preview mini-card.
    pub fn select_listing(&mut self, index: usize) -> bool {
        let Some(ref outcome) = self.last_outcome else {
            return false;
        };
        if index >= outcome.listings.len() || outcome.listings[index].details.is_none() {
            return false;
        }
        if self.inspected_listing_idx == Some(index) {
            self.inspected_listing_idx = None;
        } else {
            self.inspected_listing_idx = Some(index);
        }
        true
    }

    /// Closes the floating comparison preview mini-card if open.
    pub fn close_listing_preview(&mut self) -> bool {
        self.inspected_listing_idx.take().is_some()
    }

    /// Returns `(query_id, next_10_ids)` if additional un-fetched Trade2 results remain.
    #[must_use]
    pub fn next_fetch_batch(&self) -> Option<(String, Vec<String>)> {
        let outcome = self.last_outcome.as_ref()?;
        if outcome.fetched_count >= outcome.all_result_ids.len() {
            return None;
        }
        let next_ids: Vec<String> = outcome.all_result_ids[outcome.fetched_count..]
            .iter()
            .take(10)
            .cloned()
            .collect();
        (!next_ids.is_empty()).then(|| (outcome.query_id.clone(), next_ids))
    }

    /// Appends an additional batch of fetched listings without consuming a `Search` request.
    pub fn append_more_listings(&mut self, mut more: Vec<PriceListing>, fetched_delta: usize) {
        self.loading_more = false;
        self.trade_loading = false;
        let Some(ref mut outcome) = self.last_outcome else {
            return;
        };
        outcome.listings.append(&mut more);
        let merged = group_consecutive_listings(std::mem::take(&mut outcome.listings));
        outcome.listings = merged;
        outcome.fetched_count =
            (outcome.fetched_count + fetched_delta).min(outcome.all_result_ids.len());
        outcome.median_summary = compute_median_summary(&outcome.listings);
    }

    /// Toggles a modifier filter row by `index` and updates the query JSON.
    pub fn toggle_mod(&mut self, idx: usize) -> bool {
        let Some(sf) = self.stat_filters.get_mut(idx) else {
            return false;
        };
        if sf.stat_id.is_none() {
            return false;
        }
        sf.enabled = !sf.enabled;
        self.rebuild_query();
        true
    }

    /// Steps the minimum threshold of numeric modifier `idx` by `delta` (`+1` or `-1`) and enables it.
    pub fn nudge_mod_min(&mut self, idx: usize, delta: i32) -> bool {
        if delta == 0 {
            return false;
        }
        let Some(sf) = self.stat_filters.get_mut(idx) else {
            return false;
        };
        if sf.stat_id.is_none() || sf.option_id.is_some() || sf.rolled_value.is_none() {
            return false;
        }

        let current = sf.min.or(sf.rolled_value).unwrap_or(0.0);
        let small_fractional = sf
            .rolled_value
            .is_some_and(|v| v.abs() < 10.0 && v.fract().abs() > 1e-6);
        let step = if small_fractional { 0.5 } else { 1.0 };
        let next = ((current + f64::from(delta) * step).max(0.0) * 10.0).round() / 10.0;

        sf.min = Some(next);
        sf.enabled = true;
        self.rebuild_query();
        true
    }

    /// Updates the minimum threshold of modifier `idx` from Slint `TextInput` text without
    /// altering Slint UI model ownership during typing.
    pub fn set_mod_min_text(&mut self, idx: usize, text: &str) {
        let Some(sf) = self.stat_filters.get_mut(idx) else {
            return;
        };
        if sf.stat_id.is_none() || sf.option_id.is_some() {
            return;
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            sf.min = None;
            self.rebuild_query();
            return;
        }
        if let Some(parsed) = parse_filter_number(trimmed) {
            sf.min = Some(parsed);
            self.rebuild_query();
        }
    }

    /// Updates the maximum threshold of modifier `idx` from Slint `TextInput` text.
    pub fn set_mod_max_text(&mut self, idx: usize, text: &str) {
        let Some(sf) = self.stat_filters.get_mut(idx) else {
            return;
        };
        if sf.stat_id.is_none() || sf.option_id.is_some() {
            return;
        }
        let trimmed = text.trim();
        if trimmed.is_empty() {
            sf.max = None;
            self.rebuild_query();
            return;
        }
        if let Some(parsed) = parse_filter_number(trimmed) {
            sf.max = Some(parsed);
            self.rebuild_query();
        }
    }

    /// Toggles an item property filter chip (`"base"`, `"ilvl"`, `"combat"`, `"corrupted"`, `"online"`).
    pub fn toggle_prop(&mut self, key: &str) -> bool {
        let changed = match key {
            "base" => {
                if self.item.base_type.is_empty()
                    || self.item.category == ItemCategory::Waystone
                    || self.item.rarity == ItemRarity::Unique
                {
                    false
                } else {
                    self.filters.use_base_type = !self.filters.use_base_type;
                    true
                }
            }
            "ilvl" => {
                if self.filters.ilvl_min.is_some() {
                    self.filters.ilvl_enabled = !self.filters.ilvl_enabled;
                    true
                } else {
                    false
                }
            }
            "combat" => self.toggle_combat_prop(),
            "corrupted" => {
                if self.filters.corrupted.is_some() && self.item.rarity != ItemRarity::Currency {
                    self.filters.corrupted_enabled = !self.filters.corrupted_enabled;
                    true
                } else {
                    false
                }
            }
            "online" => {
                self.filters.online_only = !self.filters.online_only;
                true
            }
            _ => false,
        };

        if changed {
            self.rebuild_query();
        }
        changed
    }

    /// Updates the league on the active session and clears stale previous listings.
    pub fn set_league(&mut self, league: &str, dicts: &TradeDictionaries, ninja: &NinjaSnapshot) {
        self.filters.league = league.to_owned();
        self.ninja_price = ninja.lookup_item(&self.item, dicts);
        self.last_outcome = None;
        self.inspected_listing_idx = None;
        self.loading_more = false;
        self.trade_error = None;
        self.trade_status = format!("League switched to {league}. Click Search Trade to query.");
        self.rebuild_query();
    }

    /// Builds the official Trade2 browser URL for the current query (using cached `query_id` if present and unchanged).
    #[must_use]
    pub fn browser_url(&self) -> String {
        let query_id = self
            .last_outcome
            .as_ref()
            .filter(|_| !self.query_dirty)
            .map(|o| o.query_id.as_str());
        build_browser_trade_url(
            self.item.locale,
            &self.filters.league,
            query_id,
            &self.last_query_json,
        )
    }

    /// Pushes all session properties and list models to [`AppWindow`].
    ///
    /// Pass `update_mod_model = false` when triggered by `TextInput::edited` so Slint does not
    /// re-create the list delegate and drop keyboard focus/cursor position while typing.
    pub fn apply_to(&self, win: &AppWindow, dicts: &TradeDictionaries, update_mod_model: bool) {
        let locale_badge = match self.item.locale {
            Locale::Ru => "RU",
            Locale::En => "EN",
        };
        let capture_text = format!(
            "Inspected [{}] ({locale_badge}) — profile: {}",
            self.item.category.label(),
            self.filters.profile.label()
        );

        win.set_has_parsed_item(true);
        win.set_capture_has_error(false);
        win.set_capture_status_text(capture_text.into());

        win.set_item_title(self.item.display_name().into());
        win.set_item_subtitle(
            format!(
                "{} • {}",
                self.item.rarity.label(),
                self.item.category.label()
            )
            .into(),
        );
        win.set_item_rarity_color(rarity_color(self.item.rarity));
        win.set_item_meta_line(build_meta_line(&self.item).into());
        win.set_item_stats_line(build_stats_line(&self.item).into());
        win.set_item_flags_line(build_flags_line(&self.item).into());
        win.set_item_affix_summary(build_affix_summary(&self.item).into());
        win.set_active_profile(self.filters.profile.to_index());
        win.set_active_price_currency(self.filters.price_currency.to_index());
        win.set_active_price_currency_label(self.filters.price_currency.label().into());

        // poe.ninja banner
        match &self.ninja_price {
            Some(np) if np.has_market_data => {
                win.set_has_ninja_price(true);
                let stack_note = self
                    .item
                    .stack_size
                    .filter(|s| s.count > 1)
                    .map(|s| {
                        let stack_ex = np.exalted_value * f64::from(s.count);
                        let stack_div = np.divine_value * f64::from(s.count);
                        if stack_div >= 0.5 {
                            format!(
                                "  •  x{} = {:.2} div (~{:.1} ex)",
                                s.count, stack_div, stack_ex
                            )
                        } else {
                            format!("  •  x{} = {:.1} ex", s.count, stack_ex)
                        }
                    })
                    .unwrap_or_default();
                win.set_ninja_price_text(format!("~{}{stack_note}", np.formatted_price()).into());
                win.set_ninja_sub_text(
                    format!(
                        "{} ({}) • unit rate from poe.ninja/poe2",
                        np.name, np.category
                    )
                    .into(),
                );
            }
            Some(np) => {
                win.set_has_ninja_price(true);
                win.set_ninja_price_text("poe.ninja: No recent market trades".into());
                win.set_ninja_sub_text(format!("{} ({})", np.name, np.category).into());
            }
            None => {
                win.set_has_ninja_price(false);
                win.set_ninja_price_text("".into());
                win.set_ninja_sub_text("".into());
            }
        }

        // Property filter chips
        let show_base = !self.item.base_type.is_empty()
            && self.item.category != ItemCategory::Waystone
            && self.item.rarity != ItemRarity::Unique
            && !is_stackable_exchange_category(self.item.category);
        win.set_prop_base_visible(show_base);
        win.set_prop_base_active(self.filters.use_base_type);
        win.set_prop_base_label(format!("Base: {}", self.item.base_type).into());

        if let Some(ilvl) = self.filters.ilvl_min {
            win.set_prop_ilvl_visible(true);
            win.set_prop_ilvl_active(self.filters.ilvl_enabled);
            win.set_prop_ilvl_label(format!("iLvl >= {ilvl}").into());
        } else {
            win.set_prop_ilvl_visible(false);
            win.set_prop_ilvl_active(false);
            win.set_prop_ilvl_label("iLvl".into());
        }

        let (combat_visible, combat_active, combat_label) =
            combat_prop_descriptor(&self.item, &self.filters);
        win.set_prop_combat_visible(combat_visible);
        win.set_prop_combat_active(combat_active);
        win.set_prop_combat_label(combat_label.into());

        if let Some(corrupted) = self.filters.corrupted
            && self.item.rarity != ItemRarity::Currency
        {
            win.set_prop_corrupted_visible(true);
            win.set_prop_corrupted_active(self.filters.corrupted_enabled);
            let label = if corrupted {
                "Corrupted: Yes"
            } else {
                "Corrupted: No"
            };
            win.set_prop_corrupted_label(label.into());
        } else {
            win.set_prop_corrupted_visible(false);
            win.set_prop_corrupted_active(false);
        }

        win.set_prop_online_active(self.filters.online_only);

        if update_mod_model {
            let rows: Vec<PriceModFilterRow> = self
                .stat_filters
                .iter()
                .map(|sf| {
                    let raw_mod = self.item.mods.get(sf.mod_index);
                    let tier_text = match (sf.tier, raw_mod.and_then(|m| m.generation)) {
                        (Some(t), Some(generation)) => {
                            let prefix = match generation {
                                core_types::ModGeneration::Prefix => "P",
                                core_types::ModGeneration::Suffix => "S",
                                _ => "T",
                            };
                            format!("{prefix} T{t}")
                        }
                        (Some(t), None) => format!("T{t}"),
                        (None, _) => String::new(),
                    };
                    let can_filter = sf.stat_id.is_some();
                    let has_numeric =
                        can_filter && sf.option_id.is_none() && sf.rolled_value.is_some();

                    PriceModFilterRow {
                        index: sf.mod_index as i32,
                        badge: sf.badge.clone().into(),
                        tier_text: tier_text.into(),
                        text: sf.text.clone().into(),
                        meta_text: mod_meta_text(sf, raw_mod).into(),
                        is_special: is_special_kind(sf.kind),
                        is_local: sf.is_local,
                        can_filter,
                        enabled: sf.enabled,
                        has_numeric,
                        min_text: sf.min.map(fmt_num).unwrap_or_default().into(),
                        max_text: sf.max.map(fmt_num).unwrap_or_default().into(),
                    }
                })
                .collect();
            win.set_mod_filters(ModelRc::from(Rc::new(VecModel::from(rows))));
        }

        // Trade search state & listings
        win.set_trade_loading(self.trade_loading || self.loading_more);
        win.set_trade_status_text(self.trade_status.clone().into());
        win.set_trade_error_text(self.trade_error.clone().unwrap_or_default().into());

        if let Some(ref outcome) = self.last_outcome {
            let summary = match outcome.median_summary.as_deref() {
                Some(med) => format!("TRADE LISTINGS ({} total) — {med}", outcome.total),
                None => format!("TRADE LISTINGS ({} total)", outcome.total),
            };
            win.set_trade_summary_text(summary.into());

            let remaining = outcome
                .all_result_ids
                .len()
                .saturating_sub(outcome.fetched_count);
            if remaining > 0 {
                let batch = remaining.min(10);
                win.set_trade_can_load_more(true);
                win.set_trade_load_more_label(
                    format!(
                        "Load +{batch} ({}/{})",
                        outcome.fetched_count,
                        outcome.all_result_ids.len()
                    )
                    .into(),
                );
            } else {
                win.set_trade_can_load_more(false);
                win.set_trade_load_more_label("".into());
            }

            let listing_rows: Vec<TradeListingRow> = outcome
                .listings
                .iter()
                .enumerate()
                .map(|(idx, l)| {
                    to_listing_row(idx, self.inspected_listing_idx == Some(idx), l, dicts)
                })
                .collect();
            win.set_trade_listings(ModelRc::from(Rc::new(VecModel::from(listing_rows))));
        } else {
            win.set_trade_summary_text("TRADE LISTINGS".into());
            win.set_trade_can_load_more(false);
            win.set_trade_load_more_label("".into());
            win.set_trade_listings(ModelRc::from(Rc::new(
                VecModel::<TradeListingRow>::default(),
            )));
        }

        // Listed-item comparison preview mini-card
        if let Some(sel_idx) = self.inspected_listing_idx
            && let Some(listing) = self
                .last_outcome
                .as_ref()
                .and_then(|o| o.listings.get(sel_idx))
            && let Some(ref details) = listing.details
        {
            let title = if !details.name.is_empty() {
                details.name.clone()
            } else if !details.type_line.is_empty() {
                details.type_line.clone()
            } else {
                details.base_type.clone()
            };
            let subtitle = if !details.name.is_empty() && !details.type_line.is_empty() {
                details.type_line.clone()
            } else {
                String::new()
            };

            let currency_label = dicts.currency_label(&listing.price_currency);
            let price_text = if listing.price_amount > 0.0 {
                format!("{} {}", fmt_num(listing.price_amount), currency_label)
            } else {
                currency_label.to_owned()
            };
            let seller_name = if listing.seller_ign.is_empty() {
                listing.seller_account.clone()
            } else {
                format!("{} ({})", listing.seller_ign, listing.seller_account)
            };
            let mut meta_parts = Vec::new();
            if let Some(ilvl) = listing.item_level {
                meta_parts.push(format!("iLvl {ilvl}"));
            }
            if let Some(q) = listing.quality
                && q > 0
            {
                meta_parts.push(format!("Qual +{q}%"));
            }
            if details.sockets_count > 0 {
                meta_parts.push(format!("Sockets: {}", details.sockets_count));
            }
            if !listing.relative_time.is_empty() {
                meta_parts.push(format!("Listed {} ago", listing.relative_time));
            }
            if let Some(ref note) = details.note {
                meta_parts.push(note.clone());
            }

            let preview_lines =
                build_listing_preview_lines(&self.item, &self.stat_filters, listing, details);

            win.set_preview_title(title.into());
            win.set_preview_subtitle(subtitle.into());
            win.set_preview_rarity_color(frame_type_color(details.frame_type));
            win.set_preview_price_text(price_text.into());
            win.set_preview_seller_text(seller_name.into());
            win.set_preview_meta_text(meta_parts.join("  •  ").into());
            win.set_preview_req_text(details.requirements.join("  •  ").into());
            win.set_preview_corrupted(details.corrupted || listing.corrupted);
            win.set_preview_lines(ModelRc::from(Rc::new(VecModel::from(preview_lines))));
            win.set_preview_open(true);
        } else {
            win.set_preview_open(false);
            win.set_preview_lines(ModelRc::from(Rc::new(
                VecModel::<ListedItemModLine>::default(),
            )));
        }
    }

    fn toggle_combat_prop(&mut self) -> bool {
        if self.item.weapon.is_some() {
            let prefers_pdps = self.item.weapon.as_ref().is_some_and(|w| {
                w.pdps_q20.unwrap_or(0.0) >= w.edps.unwrap_or(0.0) * 1.5
                    && self.filters.pdps_min.unwrap_or(0.0) > 0.0
            });
            if (self.filters.pdps_enabled || prefers_pdps) && self.filters.pdps_min.is_some() {
                self.filters.pdps_enabled = !self.filters.pdps_enabled;
                if self.filters.pdps_enabled {
                    self.filters.dps_enabled = false;
                }
                return true;
            }
            if self.filters.dps_min.is_some() {
                self.filters.dps_enabled = !self.filters.dps_enabled;
                return true;
            }
            return false;
        }

        if let Some(ref a) = self.item.armour {
            let any_on = self.filters.armour_enabled
                || self.filters.evasion_enabled
                || self.filters.es_enabled;
            if any_on {
                self.filters.armour_enabled = false;
                self.filters.evasion_enabled = false;
                self.filters.es_enabled = false;
                return true;
            }
            let primary = [
                (0, a.armour.unwrap_or(0)),
                (1, a.evasion.unwrap_or(0)),
                (2, a.energy_shield.unwrap_or(0)),
            ]
            .into_iter()
            .max_by_key(|&(_, v)| v);
            if let Some((slot, val)) = primary
                && val > 0
            {
                match slot {
                    0 => self.filters.armour_enabled = self.filters.armour_min.is_some(),
                    1 => self.filters.evasion_enabled = self.filters.evasion_min.is_some(),
                    2 => self.filters.es_enabled = self.filters.es_min.is_some(),
                    _ => {}
                }
                return self.filters.armour_enabled
                    || self.filters.evasion_enabled
                    || self.filters.es_enabled;
            }
            return false;
        }

        if self.item.category == ItemCategory::Waystone && self.filters.waystone_tier.is_some() {
            self.filters.waystone_tier_enabled = !self.filters.waystone_tier_enabled;
            return true;
        }

        if self.item.category.is_gem() && self.filters.gem_level_min.is_some() {
            self.filters.gem_level_enabled = !self.filters.gem_level_enabled;
            return true;
        }

        false
    }

    fn rebuild_query(&mut self) {
        self.query_dirty = true;
        self.last_query_json =
            build_trade_query_json(&self.item, &self.filters, &self.stat_filters);
    }
}

fn is_stackable_exchange_category(category: ItemCategory) -> bool {
    matches!(
        category,
        ItemCategory::Currency
            | ItemCategory::Rune
            | ItemCategory::SoulCore
            | ItemCategory::Omen
            | ItemCategory::Essence
            | ItemCategory::Catalyst
            | ItemCategory::DistilledEmotion
            | ItemCategory::MapFragment
            | ItemCategory::TrialCoin
            | ItemCategory::ExpeditionLogbook
            | ItemCategory::DivinationCard
            | ItemCategory::UncutSkillGem
            | ItemCategory::UncutSpiritGem
            | ItemCategory::UncutSupportGem
    )
}

fn parse_filter_number(raw: &str) -> Option<f64> {
    let normalized = raw.replace(',', ".");
    let parsed = normalized.parse::<f64>().ok()?;
    parsed.is_finite().then_some(parsed)
}

fn combat_prop_descriptor(item: &Item, filters: &ItemQueryFilters) -> (bool, bool, String) {
    if item.weapon.is_some() {
        let prefers_pdps = item.weapon.as_ref().is_some_and(|w| {
            w.pdps_q20.unwrap_or(0.0) >= w.edps.unwrap_or(0.0) * 1.5
                && filters.pdps_min.unwrap_or(0.0) > 0.0
        });
        if (filters.pdps_enabled || prefers_pdps)
            && let Some(pdps) = filters.pdps_min
        {
            return (
                true,
                filters.pdps_enabled,
                format!("pDPS >= {}", fmt_num(pdps)),
            );
        }
        if let Some(dps) = filters.dps_min {
            return (
                true,
                filters.dps_enabled,
                format!("DPS >= {}", fmt_num(dps)),
            );
        }
        return (false, false, String::new());
    }

    if let Some(ref a) = item.armour {
        if filters.armour_enabled
            && let Some(ar) = filters.armour_min
        {
            return (true, true, format!("AR >= {ar}"));
        }
        if filters.evasion_enabled
            && let Some(ev) = filters.evasion_min
        {
            return (true, true, format!("EV >= {ev}"));
        }
        if filters.es_enabled
            && let Some(es) = filters.es_min
        {
            return (true, true, format!("ES >= {es}"));
        }

        let best = [
            ("AR", a.armour.unwrap_or(0), filters.armour_min),
            ("EV", a.evasion.unwrap_or(0), filters.evasion_min),
            ("ES", a.energy_shield.unwrap_or(0), filters.es_min),
        ]
        .into_iter()
        .max_by_key(|&(_, raw, _)| raw);

        if let Some((tag, raw, Some(min_v))) = best
            && raw > 0
        {
            return (true, false, format!("{tag} >= {min_v}"));
        }
        return (false, false, String::new());
    }

    if item.category == ItemCategory::Waystone
        && let Some(tier) = filters.waystone_tier
    {
        return (
            true,
            filters.waystone_tier_enabled,
            format!("Waystone T{tier}"),
        );
    }

    if item.category.is_gem()
        && let Some(lvl) = filters.gem_level_min
    {
        return (true, filters.gem_level_enabled, format!("Gem Lv >= {lvl}"));
    }

    (false, false, String::new())
}

fn to_listing_row(
    idx: usize,
    selected: bool,
    listing: &PriceListing,
    dicts: &TradeDictionaries,
) -> TradeListingRow {
    let currency_label = dicts.currency_label(&listing.price_currency);
    let price_text = if listing.price_amount > 0.0 {
        format!("{} {}", fmt_num(listing.price_amount), currency_label)
    } else {
        currency_label.to_owned()
    };

    let converted_text = if listing.price_currency == "exalted" {
        listing
            .normalized_divine
            .filter(|&d| d >= 0.1)
            .map(|d| format!("(~{d:.2} div)"))
            .unwrap_or_default()
    } else if listing.price_currency == "divine" {
        listing
            .normalized_exalted
            .filter(|&e| e > 0.0)
            .map(|e| format!("(~{e:.0} ex)"))
            .unwrap_or_default()
    } else {
        listing
            .normalized_exalted
            .filter(|&e| e > 0.0)
            .map(|e| format!("(~{e:.1} ex)"))
            .unwrap_or_default()
    };

    let count_badge = if listing.listed_count > 1 {
        format!("×{}", listing.listed_count)
    } else {
        String::new()
    };

    let mut meta_parts = Vec::new();
    if let Some(ilvl) = listing.item_level {
        meta_parts.push(format!("iLv {ilvl}"));
    }
    if let Some(q) = listing.quality
        && q > 0
    {
        meta_parts.push(format!("Q{q}%"));
    }
    if listing.corrupted {
        meta_parts.push("Corrupt".to_owned());
    }
    if let Some(stack) = listing.stack_size
        && stack > 1
    {
        meta_parts.push(format!("×{stack}stk"));
    }

    let seller_text = if listing.seller_ign.is_empty() {
        listing.seller_account.clone()
    } else {
        listing.seller_ign.clone()
    };

    let (status_label, status_kind) = match listing.status {
        ListingStatus::InstantBuyout => ("BUYOUT", 3),
        ListingStatus::Online => ("ONLINE", 0),
        ListingStatus::Afk => ("AFK", 1),
        ListingStatus::Offline => ("OFFLINE", 2),
    };

    let (has_details, quick_stats) = match listing.details {
        Some(ref d) => {
            let has_tooltip = !d.properties.is_empty()
                || !d.explicit_mods.is_empty()
                || !d.implicit_mods.is_empty()
                || !d.enchant_mods.is_empty()
                || !d.rune_mods.is_empty()
                || !d.fractured_mods.is_empty()
                || !d.desecrated_mods.is_empty()
                || !d.crafted_mods.is_empty();
            (has_tooltip, build_quick_stats(d))
        }
        None => (false, String::new()),
    };

    TradeListingRow {
        index: idx as i32,
        selected,
        has_details,
        quick_stats: quick_stats.into(),
        price_text: price_text.into(),
        converted_text: converted_text.into(),
        count_badge: count_badge.into(),
        meta_text: meta_parts.join(" ").into(),
        seller_text: seller_text.into(),
        age_text: listing.relative_time.clone().into(),
        status_label: status_label.into(),
        status_kind,
    }
}

fn build_quick_stats(d: &ListedItemDetails) -> String {
    let mut parts = Vec::new();
    if let Some(dps) = d.dps {
        parts.push(format!("DPS {:.0}", dps));
    }
    if let Some(ar) = d.armour {
        parts.push(format!("AR {ar}"));
    }
    if let Some(ev) = d.evasion {
        parts.push(format!("EV {ev}"));
    }
    if let Some(es) = d.energy_shield {
        parts.push(format!("ES {es}"));
    }
    let mod_count = d.fractured_mods.len()
        + d.explicit_mods.len()
        + d.desecrated_mods.len()
        + d.crafted_mods.len();
    if mod_count > 0 {
        parts.push(format!("{mod_count} mods"));
    }
    parts.join(" • ")
}

fn frame_type_color(frame_type: u8) -> Color {
    match frame_type {
        0 => Color::from_rgb_u8(200, 200, 200),
        1 => Color::from_rgb_u8(136, 136, 255),
        2 => Color::from_rgb_u8(255, 255, 119),
        3 => Color::from_rgb_u8(175, 96, 37),
        4 => Color::from_rgb_u8(27, 162, 155),
        5 => Color::from_rgb_u8(170, 158, 130),
        6 => Color::from_rgb_u8(14, 186, 255),
        9 => Color::from_rgb_u8(130, 230, 130),
        _ => Color::from_rgb_u8(223, 207, 153),
    }
}

fn mod_shape_key(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.trim().chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() {
            out.push('#');
            while let Some(&next) = chars.peek() {
                if next.is_ascii_digit() || next == '.' {
                    chars.next();
                } else {
                    break;
                }
            }
        } else {
            for lc in c.to_lowercase() {
                out.push(lc);
            }
        }
    }
    out
}

fn push_delta_f64(
    lines: &mut Vec<ListedItemModLine>,
    label: &str,
    listed: Option<f64>,
    yours: Option<f64>,
) {
    if let (Some(l_val), Some(y_val)) = (listed, yours) {
        let diff = l_val - y_val;
        let sign = if diff >= 0.5 {
            1
        } else if diff <= -0.5 {
            -1
        } else {
            0
        };
        lines.push(ListedItemModLine {
            kind: 7,
            text: format!("{label}: {:.1} ({:+.1} vs yours {:.1})", l_val, diff, y_val).into(),
            matched: false,
            delta_sign: sign,
        });
    }
}

fn push_delta_u32(
    lines: &mut Vec<ListedItemModLine>,
    label: &str,
    listed: Option<u32>,
    yours: Option<u32>,
) {
    if let (Some(l_val), Some(y_val)) = (listed, yours) {
        let diff = i64::from(l_val) - i64::from(y_val);
        let sign = if diff > 0 {
            1
        } else if diff < 0 {
            -1
        } else {
            0
        };
        lines.push(ListedItemModLine {
            kind: 7,
            text: format!("{label}: {l_val} ({diff:+} vs yours {y_val})").into(),
            matched: false,
            delta_sign: sign,
        });
    }
}

fn build_listing_preview_lines(
    yours: &Item,
    stat_filters: &[ResolvedStatFilter],
    listing: &PriceListing,
    details: &ListedItemDetails,
) -> Vec<ListedItemModLine> {
    let mut lines = Vec::new();

    if let Some(ref w) = yours.weapon {
        push_delta_f64(&mut lines, "Total DPS", details.dps, w.total_dps);
        push_delta_f64(&mut lines, "Physical DPS", details.pdps, w.pdps);
    }
    if let Some(ref a) = yours.armour {
        push_delta_u32(&mut lines, "Armour", details.armour, a.armour);
        push_delta_u32(&mut lines, "Evasion", details.evasion, a.evasion);
        push_delta_u32(
            &mut lines,
            "Energy Shield",
            details.energy_shield,
            a.energy_shield,
        );
    }
    push_delta_u32(
        &mut lines,
        "Item Level",
        listing.item_level,
        yours.item_level,
    );

    if !lines.is_empty() {
        lines.push(ListedItemModLine {
            kind: 8,
            text: String::new().into(),
            matched: false,
            delta_sign: 0,
        });
    }

    if !details.properties.is_empty() {
        for prop in &details.properties {
            let text = if prop.value.is_empty() {
                prop.name.clone()
            } else {
                format!("{}: {}", prop.name, prop.value)
            };
            lines.push(ListedItemModLine {
                kind: 0,
                text: text.into(),
                matched: false,
                delta_sign: i32::from(prop.augmented),
            });
        }
        lines.push(ListedItemModLine {
            kind: 8,
            text: String::new().into(),
            matched: false,
            delta_sign: 0,
        });
    }

    let filter_shapes: Vec<String> = stat_filters
        .iter()
        .map(|sf| mod_shape_key(&sf.text))
        .collect();
    let is_matched = |text: &str| {
        let shape = mod_shape_key(text);
        filter_shapes.contains(&shape)
    };

    let mut had_top_mods = false;
    for text in &details.enchant_mods {
        lines.push(ListedItemModLine {
            kind: 1,
            text: format!("[Enchant] {text}").into(),
            matched: is_matched(text),
            delta_sign: 0,
        });
        had_top_mods = true;
    }
    for text in &details.rune_mods {
        lines.push(ListedItemModLine {
            kind: 1,
            text: format!("[Rune] {text}").into(),
            matched: is_matched(text),
            delta_sign: 0,
        });
        had_top_mods = true;
    }
    if had_top_mods {
        lines.push(ListedItemModLine {
            kind: 8,
            text: String::new().into(),
            matched: false,
            delta_sign: 0,
        });
    }

    if !details.implicit_mods.is_empty() {
        for text in &details.implicit_mods {
            lines.push(ListedItemModLine {
                kind: 2,
                text: text.clone().into(),
                matched: is_matched(text),
                delta_sign: 0,
            });
        }
        lines.push(ListedItemModLine {
            kind: 8,
            text: String::new().into(),
            matched: false,
            delta_sign: 0,
        });
    }

    for text in &details.fractured_mods {
        lines.push(ListedItemModLine {
            kind: 3,
            text: format!("[Fractured] {text}").into(),
            matched: is_matched(text),
            delta_sign: 0,
        });
    }
    for text in &details.explicit_mods {
        lines.push(ListedItemModLine {
            kind: 4,
            text: text.clone().into(),
            matched: is_matched(text),
            delta_sign: 0,
        });
    }
    for text in &details.desecrated_mods {
        lines.push(ListedItemModLine {
            kind: 5,
            text: format!("[Desecrated] {text}").into(),
            matched: is_matched(text),
            delta_sign: 0,
        });
    }
    for text in &details.crafted_mods {
        lines.push(ListedItemModLine {
            kind: 6,
            text: format!("[Crafted] {text}").into(),
            matched: is_matched(text),
            delta_sign: 0,
        });
    }

    lines
}

fn rarity_color(rarity: ItemRarity) -> Color {
    match rarity {
        ItemRarity::Normal => Color::from_rgb_u8(200, 200, 200),
        ItemRarity::Magic => Color::from_rgb_u8(136, 136, 255),
        ItemRarity::Rare => Color::from_rgb_u8(255, 255, 119),
        ItemRarity::Unique => Color::from_rgb_u8(175, 96, 37),
        ItemRarity::Currency => Color::from_rgb_u8(170, 158, 130),
        ItemRarity::Gem => Color::from_rgb_u8(27, 162, 155),
        ItemRarity::DivinationCard => Color::from_rgb_u8(14, 186, 255),
        ItemRarity::Quest => Color::from_rgb_u8(74, 230, 58),
        ItemRarity::Unknown => Color::from_rgb_u8(223, 207, 153),
    }
}

fn build_meta_line(item: &Item) -> String {
    let mut parts = Vec::new();
    if let Some(ilvl) = item.item_level {
        parts.push(format!("iLvl {ilvl}"));
    }
    if let Some(q) = item.quality
        && q > 0
    {
        match item.quality_type.as_deref() {
            Some(t) if !t.is_empty() => parts.push(format!("Qual +{q}% ({t})")),
            _ => parts.push(format!("Qual +{q}%")),
        }
    }
    if let Some(lvl) = item.gem_level {
        parts.push(format!("Gem Lv {lvl}"));
    }
    if let Some(area) = item.area_level {
        parts.push(format!("Area Lv {area}"));
    }
    if let Some(ref sockets) = item.sockets
        && !sockets.raw.is_empty()
    {
        parts.push(format!("Sockets: {}", sockets.raw));
    }
    if let Some(stack) = item.stack_size {
        parts.push(format!("Stack {}/{}", stack.count, stack.max));
    }
    if let Some(req) = item.requirements {
        let mut reqs = Vec::new();
        if let Some(l) = req.level {
            reqs.push(format!("Lv{l}"));
        }
        if let Some(s) = req.str {
            reqs.push(format!("{s} Str"));
        }
        if let Some(d) = req.dex {
            reqs.push(format!("{d} Dex"));
        }
        if let Some(i) = req.int {
            reqs.push(format!("{i} Int"));
        }
        if !reqs.is_empty() {
            parts.push(format!("Req: {}", reqs.join(", ")));
        }
    }
    parts.join("  |  ")
}

fn build_stats_line(item: &Item) -> String {
    let mut parts = Vec::new();

    if let Some(ref w) = item.weapon {
        if let Some(pdps) = w.pdps {
            match w.pdps_q20.filter(|q| (*q - pdps).abs() >= 1.0) {
                Some(q20) => parts.push(format!("pDPS {pdps:.1} (Q20 {q20:.1})")),
                None => parts.push(format!("pDPS {pdps:.1}")),
            }
        }
        if let Some(edps) = w.edps
            && edps > 0.0
        {
            parts.push(format!("eDPS {edps:.1}"));
        }
        if let Some(total) = w.total_dps {
            match w.total_dps_q20.filter(|q| (*q - total).abs() >= 1.0) {
                Some(q20) => parts.push(format!("DPS {total:.1} (Q20 {q20:.1})")),
                None => parts.push(format!("DPS {total:.1}")),
            }
        }
        if let Some(aps) = w.attacks_per_second {
            parts.push(format!("APS {aps:.2}"));
        }
        if let Some(crit) = w.crit_chance {
            parts.push(format!("Crit {crit:.2}%"));
        }
        if let Some(spirit) = w.spirit {
            parts.push(format!("Spirit {spirit}"));
        }
    }

    if let Some(ref a) = item.armour {
        if let Some(ar) = a.armour {
            match a.armour_q20.filter(|&q| q > ar) {
                Some(q20) => parts.push(format!("Armour {ar} (Q20 {q20})")),
                None => parts.push(format!("Armour {ar}")),
            }
        }
        if let Some(ev) = a.evasion {
            match a.evasion_q20.filter(|&q| q > ev) {
                Some(q20) => parts.push(format!("Evasion {ev} (Q20 {q20})")),
                None => parts.push(format!("Evasion {ev}")),
            }
        }
        if let Some(es) = a.energy_shield {
            match a.energy_shield_q20.filter(|&q| q > es) {
                Some(q20) => parts.push(format!("ES {es} (Q20 {q20})")),
                None => parts.push(format!("ES {es}")),
            }
        }
        if let Some(ward) = a.runic_ward {
            parts.push(format!("Ward {ward}"));
        }
        if let Some(block) = a.block_chance {
            parts.push(format!("Block {block}%"));
        }
    }

    if let Some(ref ws) = item.waystone {
        if let Some(tier) = ws.tier {
            parts.push(format!("Waystone Tier {tier}"));
        }
        if let Some(pack) = ws.pack_size {
            parts.push(format!("Pack +{pack}%"));
        }
        if let Some(rarity) = ws.item_rarity {
            parts.push(format!("Rarity +{rarity}%"));
        }
        if let Some(rev) = ws.revives {
            parts.push(format!("Revives {rev}"));
        }
    }

    parts.join("  •  ")
}

fn build_flags_line(item: &Item) -> String {
    let mut flags = Vec::new();
    let f = &item.flags;
    if f.unidentified {
        match f.unidentified_tier {
            Some(t) => flags.push(format!("Unidentified (Tier {t})")),
            None => flags.push("Unidentified".to_owned()),
        }
    }
    if f.twice_corrupted {
        flags.push("Twice Corrupted".to_owned());
    } else if item.corrupted || f.corrupted {
        flags.push("Corrupted".to_owned());
    }
    if f.fractured {
        flags.push("Fractured".to_owned());
    }
    if f.desecrated {
        flags.push("Desecrated".to_owned());
    }
    if f.forgemarked {
        flags.push("Forgemarked".to_owned());
    }
    if f.sanctified {
        flags.push("Sanctified".to_owned());
    }
    if f.mirrored {
        flags.push("Mirrored".to_owned());
    }
    if f.unmodifiable && !item.corrupted && !f.mirrored {
        flags.push("Unmodifiable".to_owned());
    }
    if f.foil {
        flags.push("Foil".to_owned());
    }
    if f.synthesised {
        flags.push("Synthesised".to_owned());
    }
    if let Some(ref note) = item.price_note {
        flags.push(format!("Note: {note}"));
    }
    flags.join("  •  ")
}

fn build_affix_summary(item: &Item) -> String {
    if item.mods.is_empty() {
        return String::new();
    }
    let prefixes = item.prefix_count();
    let suffixes = item.suffix_count();
    if prefixes > 0 || suffixes > 0 {
        format!("{prefixes}P / {suffixes}S  •  {} mods", item.mods.len())
    } else {
        format!("{} mods", item.mods.len())
    }
}

fn is_special_kind(kind: ModKind) -> bool {
    matches!(
        kind,
        ModKind::Fractured | ModKind::Desecrated | ModKind::Sanctum | ModKind::Enchant
    )
}

fn mod_meta_text(sf: &ResolvedStatFilter, raw_mod: Option<&StatMod>) -> String {
    let mut parts = Vec::new();
    if sf.stat_id.is_none() {
        parts.push("Unmapped stat".to_owned());
    } else if let Some(val) = sf.rolled_value {
        match (sf.roll_min, sf.roll_max) {
            (Some(lo), Some(hi)) => {
                parts.push(format!(
                    "Roll: {} [{}-{}]",
                    fmt_num(val),
                    fmt_num(lo),
                    fmt_num(hi)
                ));
            }
            _ => parts.push(format!("Rolled: {}", fmt_num(val))),
        }
    }
    if let Some(m) = raw_mod {
        if let Some(ref affix) = m.affix_name {
            parts.push(affix.clone());
        }
        if !m.tags.is_empty() {
            parts.push(m.tags.join(", "));
        }
    }
    parts.join("  •  ")
}

fn fmt_num(val: f64) -> String {
    if (val.fract()).abs() < 1e-6 {
        format!("{val:.0}")
    } else {
        let s = format!("{val:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_types::{ItemFlags, ModGeneration, StatValue};

    fn test_dicts() -> TradeDictionaries {
        let raw_stats = r##"{
            "result": [
                {
                    "id": "explicit",
                    "entries": [
                        {"id": "explicit.stat_life", "text": "+# to maximum Life"},
                        {"id": "explicit.stat_fire", "text": "+#% to Fire Resistance"}
                    ]
                }
            ]
        }"##;
        TradeDictionaries::from_raw_json(Locale::En, None, Some(raw_stats), None, None).unwrap()
    }

    fn base_item(rarity: ItemRarity, category: ItemCategory, base: &str) -> Item {
        Item {
            locale: Locale::En,
            rarity,
            category,
            item_class: String::new(),
            name: None,
            base_type: base.to_owned(),
            item_level: Some(82),
            quality: None,
            quality_type: None,
            gem_level: None,
            area_level: None,
            uses_remaining: None,
            number_of_trials: None,
            charm_slots: None,
            requirements: None,
            sockets: None,
            stack_size: None,
            weapon: None,
            armour: None,
            waystone: None,
            flags: ItemFlags::default(),
            corrupted: false,
            price_note: None,
            has_advanced_mod_desc: true,
            mods: Vec::new(),
            raw_text: String::new(),
        }
    }

    #[test]
    fn skips_trade2_auto_search_when_stackable_currency_matches_poe_ninja() {
        let dicts = test_dicts();
        let mut ninja = NinjaSnapshot::default();
        ninja.prices.insert(
            "divine orb".to_owned(),
            NinjaPrice {
                name: "Divine Orb".to_owned(),
                category: "Currency".to_owned(),
                divine_value: 1.0,
                exalted_value: 45.0,
                chaos_value: Some(12.0),
                primary_currency: "divine".to_owned(),
                has_market_data: true,
            },
        );

        let div = base_item(ItemRarity::Currency, ItemCategory::Currency, "Divine Orb");
        let session = PriceCheckSession::new_from_item(
            div,
            "Standard",
            PriceCurrencyFilter::default(),
            &dicts,
            &ninja,
        );
        assert!(session.ninja_price.is_some());
        assert!(!session.should_auto_search_trade());

        // Unique items must still auto-search Trade2 even if present on poe.ninja.
        ninja.prices.insert(
            "headhunter".to_owned(),
            NinjaPrice {
                name: "Headhunter".to_owned(),
                category: "UniqueAccessory".to_owned(),
                divine_value: 40.0,
                exalted_value: 1800.0,
                chaos_value: None,
                primary_currency: "divine".to_owned(),
                has_market_data: true,
            },
        );
        let mut hh = base_item(ItemRarity::Unique, ItemCategory::Belt, "Heavy Belt");
        hh.name = Some("Headhunter".to_owned());
        let hh_session = PriceCheckSession::new_from_item(
            hh,
            "Standard",
            PriceCurrencyFilter::default(),
            &dicts,
            &ninja,
        );
        assert!(hh_session.ninja_price.is_some());
        assert!(hh_session.should_auto_search_trade());
    }

    #[test]
    fn session_profile_switch_prop_toggle_and_mod_nudge_edit_update_query() {
        let dicts = test_dicts();
        let ninja = NinjaSnapshot::default();

        let mut ring = base_item(ItemRarity::Rare, ItemCategory::Ring, "Prismatic Ring");
        ring.name = Some("Spirit Band".to_owned());
        ring.mods = vec![StatMod {
            raw_text: "+80 to maximum Life".to_owned(),
            template: "+# to maximum Life".to_owned(),
            kind: ModKind::Explicit,
            generation: Some(ModGeneration::Prefix),
            affix_name: None,
            tier: Some(2),
            rank: None,
            tags: Vec::new(),
            scope: core_types::ModScope::Global,
            unscalable: false,
            forgemarked: false,
            values: vec![StatValue::with_range(80.0, 70.0, 89.0)],
        }];

        let mut session = PriceCheckSession::new_from_item(
            ring,
            "Standard",
            PriceCurrencyFilter::default(),
            &dicts,
            &ninja,
        );
        assert_eq!(session.filters.profile, SearchProfile::QuickPrice);
        assert!(session.stat_filters[0].enabled);
        assert_eq!(session.stat_filters[0].min, Some(68.0));

        // Switch profile -> Exact
        session.switch_profile(SearchProfile::Exact, &dicts);
        assert_eq!(session.filters.profile, SearchProfile::Exact);
        assert_eq!(session.stat_filters[0].min, Some(80.0));
        assert!(session.filters.ilvl_enabled);

        // Nudge min up & down
        assert!(session.nudge_mod_min(0, 1));
        assert_eq!(session.stat_filters[0].min, Some(81.0));
        assert!(session.nudge_mod_min(0, -2));
        assert_eq!(session.stat_filters[0].min, Some(79.0));

        // Text edit min & max
        session.set_mod_min_text(0, "75");
        session.set_mod_max_text(0, "85");
        assert_eq!(
            session.last_query_json["query"]["stats"][0]["filters"][0]["value"]["min"],
            75.0
        );
        assert_eq!(
            session.last_query_json["query"]["stats"][0]["filters"][0]["value"]["max"],
            85.0
        );

        // Toggle mod off
        assert!(session.toggle_mod(0));
        assert!(!session.stat_filters[0].enabled);
        assert!(
            session.last_query_json["query"]["stats"][0]["filters"]
                .as_array()
                .unwrap()
                .is_empty()
        );

        // Toggle property chips
        assert!(session.toggle_prop("ilvl"));
        assert!(!session.filters.ilvl_enabled);
        assert!(session.toggle_prop("online"));
        assert_eq!(session.last_query_json["query"]["status"]["option"], "any");
    }

    #[test]
    fn preview_card_compares_stats_highlights_matching_mods_and_paginates() {
        let dicts = test_dicts();
        let ninja = NinjaSnapshot::default();

        let mut bow = base_item(ItemRarity::Rare, ItemCategory::Bow, "Cultist Bow");
        bow.name = Some("Own Bow".to_owned());
        bow.item_level = Some(80);
        bow.weapon = Some(core_types::WeaponStats {
            total_dps: Some(400.0),
            pdps: Some(300.0),
            ..Default::default()
        });
        bow.mods = vec![StatMod {
            raw_text: "+80 to maximum Life".to_owned(),
            template: "+# to maximum Life".to_owned(),
            kind: ModKind::Explicit,
            generation: Some(ModGeneration::Prefix),
            affix_name: None,
            tier: Some(2),
            rank: None,
            tags: Vec::new(),
            scope: core_types::ModScope::Global,
            unscalable: false,
            forgemarked: false,
            values: vec![StatValue::plain(80.0)],
        }];

        let mut session = PriceCheckSession::new_from_item(
            bow,
            "Standard",
            PriceCurrencyFilter::default(),
            &dicts,
            &ninja,
        );
        session.last_outcome = Some(TradeSearchOutcome {
            query_id: "q123".to_owned(),
            total: 25,
            listings: vec![PriceListing {
                id: "l1".to_owned(),
                price_amount: 3.0,
                price_currency: "divine".to_owned(),
                normalized_divine: Some(3.0),
                normalized_exalted: Some(300.0),
                seller_account: "Acc".to_owned(),
                seller_ign: "Seller".to_owned(),
                status: ListingStatus::Online,
                indexed_at: String::new(),
                relative_time: "5m".to_owned(),
                item_level: Some(82),
                quality: Some(20),
                corrupted: false,
                stack_size: None,
                listed_count: 1,
                details: Some(ListedItemDetails {
                    name: "Other Bow".to_owned(),
                    type_line: "Cultist Bow".to_owned(),
                    base_type: "Cultist Bow".to_owned(),
                    frame_type: 2,
                    dps: Some(450.0),
                    pdps: Some(350.0),
                    explicit_mods: vec![
                        "+95 to maximum Life".to_owned(),
                        "Adds 10 to 20 Fire Damage".to_owned(),
                    ],
                    ..Default::default()
                }),
            }],
            trade_url: "https://example.invalid".to_owned(),
            median_summary: None,
            all_result_ids: vec!["l1".into(), "l2".into(), "l3".into()],
            fetched_count: 1,
        });

        assert!(session.select_listing(0));
        assert_eq!(session.inspected_listing_idx, Some(0));

        let listing = &session.last_outcome.as_ref().unwrap().listings[0];
        let lines = build_listing_preview_lines(
            &session.item,
            &session.stat_filters,
            listing,
            listing.details.as_ref().unwrap(),
        );
        assert!(
            lines.iter().any(|l| l.kind == 7
                && l.delta_sign == 1
                && l.text.contains("+50.0 vs yours 400.0"))
        );
        assert!(
            lines
                .iter()
                .any(|l| l.kind == 4 && l.matched && l.text == "+95 to maximum Life")
        );
        assert!(
            lines
                .iter()
                .any(|l| l.kind == 4 && !l.matched && l.text == "Adds 10 to 20 Fire Damage")
        );

        // Pagination batch + append
        let (qid, batch) = session.next_fetch_batch().unwrap();
        assert_eq!(qid, "q123");
        assert_eq!(batch, vec!["l2", "l3"]);
        session.append_more_listings(Vec::new(), 2);
        assert!(session.next_fetch_batch().is_none());

        assert!(session.close_listing_preview());
        assert_eq!(session.inspected_listing_idx, None);
    }

    #[test]
    fn price_currency_filter_persists_across_profile_switch_and_updates_browser_url() {
        let dicts = test_dicts();
        let ninja = NinjaSnapshot::default();
        let ring = base_item(ItemRarity::Rare, ItemCategory::Ring, "Prismatic Ring");

        let mut session = PriceCheckSession::new_from_item(
            ring,
            "Standard",
            PriceCurrencyFilter::ExaltedEquivalent,
            &dicts,
            &ninja,
        );
        session.query_dirty = false;
        session.last_outcome = Some(TradeSearchOutcome {
            query_id: "q123".to_owned(),
            total: 1,
            listings: Vec::new(),
            trade_url: "https://www.pathofexile.com/trade2/search/poe2/Standard/q123".to_owned(),
            median_summary: None,
            all_result_ids: Vec::new(),
            fetched_count: 0,
        });
        assert!(session.browser_url().ends_with("/q123"));

        assert!(session.set_price_currency(PriceCurrencyFilter::Divine));
        assert!(!session.set_price_currency(PriceCurrencyFilter::Divine));
        assert!(session.query_dirty);
        assert_eq!(
            session.last_query_json["query"]["filters"]["trade_filters"]["filters"]["price"]["option"],
            "divine"
        );
        let browser = session.browser_url();
        assert!(browser.contains("?q="));
        assert!(browser.contains("divine"));

        session.switch_profile(SearchProfile::Broad, &dicts);
        assert_eq!(session.filters.price_currency, PriceCurrencyFilter::Divine);
        assert_eq!(
            session.last_query_json["query"]["filters"]["trade_filters"]["filters"]["price"]["option"],
            "divine"
        );
    }
}
