//! Search profiles (`QuickPrice`, `Exact`, `Broad`, `CraftingBase`) and PoE 2 Trade API JSON
//! query constructor.

use core_types::{
    Item, ItemCategory, ItemQueryFilters, ItemRarity, Locale, ModKind, ModScope,
    PriceCurrencyFilter, ResolvedStatFilter, SearchProfile, StatMod,
};
use serde_json::{Map, Value, json};

use crate::data_cache::{TradeDictionaries, trade_host};
use crate::stat_matcher::match_mod_to_stat;

/// Chooses the default [`SearchProfile`] for an inspected item.
///
/// Normal modifiable equipment at `ilvl >= 78` defaults to [`SearchProfile::CraftingBase`]
/// because PoE 2 has no Orb of Scouring (white crafting bases are searched separately).
#[must_use]
pub fn suggest_default_profile(item: &Item) -> SearchProfile {
    let is_equipment = item.category.is_weapon()
        || item.category.is_armour()
        || matches!(
            item.category,
            ItemCategory::Ring | ItemCategory::Amulet | ItemCategory::Belt | ItemCategory::Quiver
        );

    if is_equipment
        && item.rarity == ItemRarity::Normal
        && item.flags.is_modifiable()
        && item.item_level.unwrap_or(0) >= 78
    {
        SearchProfile::CraftingBase
    } else {
        SearchProfile::QuickPrice
    }
}

/// Builds item property filters and mapped modifier filters for the selected [`SearchProfile`].
#[must_use]
pub fn build_filters_for_profile(
    item: &Item,
    profile: SearchProfile,
    league: &str,
    dicts: &TradeDictionaries,
) -> (ItemQueryFilters, Vec<ResolvedStatFilter>) {
    let mut filters = ItemQueryFilters {
        profile,
        league: league.to_owned(),
        use_base_type: should_use_base_type(item, profile),
        rarity_filter: rarity_option(item, profile),
        ilvl_min: item.item_level,
        ilvl_enabled: matches!(profile, SearchProfile::Exact | SearchProfile::CraftingBase),
        quality_min: item.quality,
        quality_enabled: matches!(profile, SearchProfile::Exact) && item.quality.is_some(),
        sockets_min: item
            .sockets
            .as_ref()
            .map(|s| s.augment_sockets.max(s.gem_sockets))
            .filter(|&n| n > 0),
        sockets_enabled: false,
        dps_min: item
            .weapon
            .as_ref()
            .and_then(|w| w.total_dps_q20.or(w.total_dps))
            .map(|v| floor_nice(v * 0.90)),
        dps_enabled: false,
        pdps_min: item
            .weapon
            .as_ref()
            .and_then(|w| w.pdps_q20.or(w.pdps))
            .map(|v| floor_nice(v * 0.90)),
        pdps_enabled: false,
        armour_min: item
            .armour
            .as_ref()
            .and_then(|a| a.armour_q20.or(a.armour))
            .map(|v| floor_u32(v, 0.90)),
        armour_enabled: false,
        evasion_min: item
            .armour
            .as_ref()
            .and_then(|a| a.evasion_q20.or(a.evasion))
            .map(|v| floor_u32(v, 0.90)),
        evasion_enabled: false,
        es_min: item
            .armour
            .as_ref()
            .and_then(|a| a.energy_shield_q20.or(a.energy_shield))
            .map(|v| floor_u32(v, 0.90)),
        es_enabled: false,
        waystone_tier: item.waystone.as_ref().and_then(|w| w.tier),
        waystone_tier_enabled: item.category == ItemCategory::Waystone
            && item.waystone.as_ref().and_then(|w| w.tier).is_some(),
        gem_level_min: item.gem_level,
        gem_level_enabled: item.category.is_gem() && item.gem_level.is_some(),
        corrupted: Some(item.corrupted),
        corrupted_enabled: match profile {
            SearchProfile::QuickPrice => !item.corrupted && item.rarity != ItemRarity::Currency,
            SearchProfile::Exact => true,
            SearchProfile::Broad => false,
            SearchProfile::CraftingBase => !item.corrupted,
        },
        fractured: Some(item.flags.fractured),
        fractured_enabled: matches!(profile, SearchProfile::Exact) && item.flags.fractured,
        online_only: true,
        price_currency: PriceCurrencyFilter::default(),
    };

    // Enable weapon DPS / primary armour defence filters on QuickPrice & Exact when appropriate.
    match profile {
        SearchProfile::QuickPrice => {
            if let Some(ref w) = item.weapon {
                if w.pdps_q20.unwrap_or(0.0) >= w.edps.unwrap_or(0.0) * 1.5
                    && filters.pdps_min.unwrap_or(0.0) > 0.0
                {
                    filters.pdps_enabled = true;
                } else if filters.dps_min.unwrap_or(0.0) > 0.0 {
                    filters.dps_enabled = true;
                }
            }
            enable_primary_defence(item, &mut filters);
        }
        SearchProfile::Exact => {
            if filters.dps_min.is_some() {
                filters.dps_enabled = true;
                filters.dps_min = item.weapon.as_ref().and_then(|w| w.total_dps);
            }
            if let Some(ref a) = item.armour {
                filters.armour_min = a.armour;
                filters.armour_enabled = a.armour.is_some();
                filters.evasion_min = a.evasion;
                filters.evasion_enabled = a.evasion.is_some();
                filters.es_min = a.energy_shield;
                filters.es_enabled = a.energy_shield.is_some();
            }
            if filters.sockets_min.is_some() {
                filters.sockets_enabled = true;
            }
        }
        SearchProfile::Broad | SearchProfile::CraftingBase => {}
    }

    let mut stat_filters = resolve_stat_filters(item, dicts);
    apply_profile_stat_selection(item, profile, &mut stat_filters);

    (filters, stat_filters)
}

fn should_use_base_type(item: &Item, profile: SearchProfile) -> bool {
    if item.rarity == ItemRarity::Unique {
        return true;
    }
    if item.category == ItemCategory::Waystone {
        // Waystones filter by `map_filters.map_tier` + `category: "map.waystone"` instead of base name.
        return false;
    }
    match profile {
        SearchProfile::Exact | SearchProfile::CraftingBase => true,
        SearchProfile::QuickPrice => matches!(
            item.category,
            ItemCategory::Ring
                | ItemCategory::Amulet
                | ItemCategory::Belt
                | ItemCategory::Jewel
                | ItemCategory::TimelessJewel
                | ItemCategory::Tablet
                | ItemCategory::Relic
                | ItemCategory::Charm
                | ItemCategory::Currency
                | ItemCategory::Rune
                | ItemCategory::SoulCore
                | ItemCategory::Omen
                | ItemCategory::Essence
                | ItemCategory::Catalyst
                | ItemCategory::DistilledEmotion
                | ItemCategory::MapFragment
                | ItemCategory::TrialCoin
                | ItemCategory::ExpeditionLogbook
                | ItemCategory::SkillGem
                | ItemCategory::SupportGem
                | ItemCategory::MetaGem
                | ItemCategory::UncutSkillGem
                | ItemCategory::UncutSpiritGem
                | ItemCategory::UncutSupportGem
                | ItemCategory::DivinationCard
        ),
        SearchProfile::Broad => matches!(
            item.category,
            ItemCategory::Currency
                | ItemCategory::Rune
                | ItemCategory::SoulCore
                | ItemCategory::Omen
                | ItemCategory::Essence
                | ItemCategory::Catalyst
                | ItemCategory::DistilledEmotion
                | ItemCategory::SkillGem
                | ItemCategory::SupportGem
                | ItemCategory::MetaGem
                | ItemCategory::UncutSkillGem
                | ItemCategory::UncutSpiritGem
                | ItemCategory::UncutSupportGem
        ),
    }
}

fn rarity_option(item: &Item, profile: SearchProfile) -> Option<String> {
    if item.rarity == ItemRarity::Unique && !item.flags.unidentified {
        return Some(if item.flags.foil {
            "uniquefoil".to_owned()
        } else {
            "unique".to_owned()
        });
    }
    match profile {
        SearchProfile::CraftingBase => {
            if item.rarity == ItemRarity::Normal {
                Some("normal".to_owned())
            } else {
                Some("nonunique".to_owned())
            }
        }
        SearchProfile::Exact => match item.rarity {
            ItemRarity::Normal => Some("normal".to_owned()),
            ItemRarity::Magic => Some("magic".to_owned()),
            ItemRarity::Rare => Some("rare".to_owned()),
            ItemRarity::Unique => Some("unique".to_owned()),
            _ => None,
        },
        SearchProfile::QuickPrice | SearchProfile::Broad => None,
    }
}

fn enable_primary_defence(item: &Item, filters: &mut ItemQueryFilters) {
    let Some(ref a) = item.armour else { return };
    let max_def = [
        (0, a.armour.unwrap_or(0)),
        (1, a.evasion.unwrap_or(0)),
        (2, a.energy_shield.unwrap_or(0)),
    ]
    .into_iter()
    .max_by_key(|&(_, v)| v);

    if let Some((slot, val)) = max_def
        && val > 0
    {
        match slot {
            0 => filters.armour_enabled = true,
            1 => filters.evasion_enabled = true,
            2 => filters.es_enabled = true,
            _ => {}
        }
    }
}

fn resolve_stat_filters(item: &Item, dicts: &TradeDictionaries) -> Vec<ResolvedStatFilter> {
    item.mods
        .iter()
        .enumerate()
        .map(|(idx, stat_mod)| {
            let matched = match_mod_to_stat(stat_mod, dicts);
            let (stat_id, option_id) = match matched {
                Some((id, opt)) => (Some(id), opt),
                None => (None, None),
            };
            let rolled = compute_scalar_roll(stat_mod);
            let (roll_min, roll_max) = stat_mod
                .values
                .first()
                .map(|v| (v.min, v.max))
                .unwrap_or((None, None));

            ResolvedStatFilter {
                mod_index: idx,
                stat_id,
                option_id,
                text: stat_mod.raw_text.clone(),
                kind: stat_mod.kind,
                tier: stat_mod.tier,
                enabled: false,
                min: None,
                max: None,
                rolled_value: rolled,
                roll_min,
                roll_max,
                is_local: stat_mod.scope == ModScope::Local,
                badge: stat_mod.kind.badge().to_owned(),
            }
        })
        .collect()
}

fn apply_profile_stat_selection(
    item: &Item,
    profile: SearchProfile,
    stats: &mut [ResolvedStatFilter],
) {
    // Skip local damage/defence mods when DPS or primary armour filter already captures them on QuickPrice.
    let weapon_has_dps = item
        .weapon
        .as_ref()
        .and_then(|w| w.total_dps)
        .is_some_and(|d| d > 0.0);

    match profile {
        SearchProfile::QuickPrice => {
            let mut enabled_count = 0usize;
            for sf in stats.iter_mut() {
                if sf.stat_id.is_none() {
                    continue;
                }
                if sf.kind == ModKind::Augment || sf.kind == ModKind::Skill {
                    continue;
                }
                // For weapons with DPS search, skip local flat/increased damage lines since DPS aggregates them.
                if weapon_has_dps && sf.is_local && sf.kind != ModKind::Fractured {
                    continue;
                }
                if matches!(
                    sf.kind,
                    ModKind::Explicit
                        | ModKind::Fractured
                        | ModKind::Desecrated
                        | ModKind::Crafted
                        | ModKind::Sanctum
                ) {
                    if enabled_count < 4 {
                        sf.enabled = true;
                        sf.min = sf.rolled_value.map(|v| floor_nice(v * 0.85));
                        enabled_count += 1;
                    }
                } else if sf.kind == ModKind::Implicit && item.rarity == ItemRarity::Unique {
                    sf.enabled = true;
                    sf.min = sf.rolled_value.map(|v| floor_nice(v * 0.85));
                }
            }
        }
        SearchProfile::Exact => {
            for sf in stats.iter_mut() {
                if sf.stat_id.is_none() || sf.kind == ModKind::Augment || sf.kind == ModKind::Skill
                {
                    continue;
                }
                sf.enabled = true;
                sf.min = sf.rolled_value;
            }
        }
        SearchProfile::Broad => {
            let mut enabled_count = 0usize;
            for sf in stats.iter_mut() {
                if sf.stat_id.is_none() {
                    continue;
                }
                if weapon_has_dps && sf.is_local {
                    continue;
                }
                if matches!(
                    sf.kind,
                    ModKind::Explicit | ModKind::Fractured | ModKind::Desecrated | ModKind::Sanctum
                ) && enabled_count < 3
                {
                    sf.enabled = true;
                    sf.min = sf.rolled_value.map(|v| floor_nice(v * 0.75));
                    enabled_count += 1;
                }
            }
        }
        SearchProfile::CraftingBase => {
            for sf in stats.iter_mut() {
                if sf.stat_id.is_some() && sf.kind == ModKind::Fractured {
                    sf.enabled = true;
                    sf.min = sf.rolled_value.map(|v| floor_nice(v * 0.90));
                } else {
                    sf.enabled = false;
                    sf.min = None;
                    sf.max = None;
                }
            }
        }
    }
}

fn compute_scalar_roll(stat_mod: &StatMod) -> Option<f64> {
    match stat_mod.values.as_slice() {
        [] => None,
        [single] => Some(single.value),
        [a, b] => Some((a.value + b.value) * 0.5),
        [a, b, c, d] => Some((a.value + b.value + c.value + d.value) * 0.25),
        many => Some(many[0].value),
    }
}

#[must_use]
fn floor_nice(val: f64) -> f64 {
    if val >= 10.0 {
        val.floor()
    } else {
        (val * 10.0).floor() / 10.0
    }
}

#[must_use]
fn floor_u32(val: u32, factor: f64) -> u32 {
    (f64::from(val) * factor).floor().max(0.0) as u32
}

/// Builds a PoE 2 `/api/trade2/search/poe2/{league}` JSON request payload.
#[must_use]
pub fn build_trade_query_json(
    item: &Item,
    filters: &ItemQueryFilters,
    stats: &[ResolvedStatFilter],
) -> Value {
    let mut query = Map::new();
    let status_option = if filters.online_only {
        "available"
    } else {
        "any"
    };
    query.insert("status".to_owned(), json!({ "option": status_option }));

    if item.rarity == ItemRarity::Unique
        && !item.flags.unidentified
        && let Some(ref unique_name) = item.name
        && !unique_name.is_empty()
    {
        query.insert("name".to_owned(), json!(unique_name));
    }

    if filters.use_base_type && !item.base_type.is_empty() {
        query.insert("type".to_owned(), json!(item.base_type));
    }

    let mut all_filters = Map::new();

    // type_filters
    let mut type_filters = Map::new();
    if let Some(cat_id) = item.category.trade_category_id() {
        type_filters.insert("category".to_owned(), json!({ "option": cat_id }));
    }
    if let Some(ref rarity) = filters.rarity_filter {
        type_filters.insert("rarity".to_owned(), json!({ "option": rarity }));
    }
    if filters.ilvl_enabled
        && let Some(ilvl) = filters.ilvl_min
    {
        type_filters.insert("ilvl".to_owned(), json!({ "min": ilvl }));
    }
    if filters.quality_enabled
        && let Some(q) = filters.quality_min
    {
        type_filters.insert("quality".to_owned(), json!({ "min": q }));
    }
    if !type_filters.is_empty() {
        all_filters.insert(
            "type_filters".to_owned(),
            json!({ "filters": type_filters }),
        );
    }

    // equipment_filters
    let mut eq_filters = Map::new();
    if filters.dps_enabled
        && let Some(dps) = filters.dps_min
    {
        eq_filters.insert("dps".to_owned(), json!({ "min": dps }));
    }
    if filters.pdps_enabled
        && let Some(pdps) = filters.pdps_min
    {
        eq_filters.insert("pdps".to_owned(), json!({ "min": pdps }));
    }
    if filters.armour_enabled
        && let Some(ar) = filters.armour_min
    {
        eq_filters.insert("ar".to_owned(), json!({ "min": ar }));
    }
    if filters.evasion_enabled
        && let Some(ev) = filters.evasion_min
    {
        eq_filters.insert("ev".to_owned(), json!({ "min": ev }));
    }
    if filters.es_enabled
        && let Some(es) = filters.es_min
    {
        eq_filters.insert("es".to_owned(), json!({ "min": es }));
    }
    if filters.sockets_enabled
        && let Some(sockets) = filters.sockets_min
    {
        eq_filters.insert("rune_sockets".to_owned(), json!({ "min": sockets }));
    }
    if !eq_filters.is_empty() {
        all_filters.insert(
            "equipment_filters".to_owned(),
            json!({ "filters": eq_filters }),
        );
    }

    // map_filters (Waystones)
    let mut map_filters = Map::new();
    if filters.waystone_tier_enabled
        && let Some(tier) = filters.waystone_tier
    {
        map_filters.insert("map_tier".to_owned(), json!({ "min": tier, "max": tier }));
    }
    if !map_filters.is_empty() {
        all_filters.insert("map_filters".to_owned(), json!({ "filters": map_filters }));
    }

    // misc_filters
    let mut misc_filters = Map::new();
    if filters.gem_level_enabled
        && let Some(lvl) = filters.gem_level_min
    {
        misc_filters.insert("gem_level".to_owned(), json!({ "min": lvl }));
    }
    if filters.corrupted_enabled
        && let Some(corrupted) = filters.corrupted
    {
        misc_filters.insert(
            "corrupted".to_owned(),
            json!({ "option": corrupted.to_string() }),
        );
    }
    if filters.fractured_enabled
        && let Some(fractured) = filters.fractured
    {
        misc_filters.insert(
            "fractured_item".to_owned(),
            json!({ "option": fractured.to_string() }),
        );
    }
    if !misc_filters.is_empty() {
        all_filters.insert(
            "misc_filters".to_owned(),
            json!({ "filters": misc_filters }),
        );
    }

    // trade_filters (buyout currency equivalent)
    let mut trade_filters = Map::new();
    if let Some(price_opt) = filters.price_currency.as_trade_option() {
        trade_filters.insert("price".to_owned(), json!({ "option": price_opt }));
    }
    if !trade_filters.is_empty() {
        all_filters.insert(
            "trade_filters".to_owned(),
            json!({ "filters": trade_filters }),
        );
    }

    query.insert("filters".to_owned(), Value::Object(all_filters));

    // stats
    let stat_entries: Vec<Value> = stats
        .iter()
        .filter(|s| s.enabled)
        .filter_map(|s| {
            let id = s.stat_id.as_ref()?.clone();
            let mut val_obj = Map::new();
            if let Some(opt) = s.option_id {
                val_obj.insert("option".to_owned(), json!(opt));
            } else {
                if let Some(min) = s.min {
                    val_obj.insert("min".to_owned(), json!(min));
                }
                if let Some(max) = s.max {
                    val_obj.insert("max".to_owned(), json!(max));
                }
            }
            Some(json!({
                "id": id,
                "value": Value::Object(val_obj),
                "disabled": false
            }))
        })
        .collect();

    query.insert(
        "stats".to_owned(),
        json!([{
            "type": "and",
            "filters": stat_entries
        }]),
    );

    json!({
        "query": Value::Object(query),
        "sort": { "price": "asc" }
    })
}

/// Builds the direct browser URL for opening a Trade2 search on `pathofexile.com` / `ru.pathofexile.com`.
#[must_use]
pub fn build_browser_trade_url(
    locale: Locale,
    league: &str,
    query_id: Option<&str>,
    query_json: &Value,
) -> String {
    let host = trade_host(locale);
    let mut url = url::Url::parse(host)
        .unwrap_or_else(|_| url::Url::parse("https://www.pathofexile.com").expect("valid host"));
    if let Ok(mut segments) = url.path_segments_mut() {
        segments.extend(["trade2", "search", "poe2", league]);
        if let Some(id) = query_id.filter(|id| !id.is_empty()) {
            segments.push(id);
        }
    }
    if query_id.filter(|id| !id.is_empty()).is_none() {
        let q_param = query_json
            .get("query")
            .map_or_else(|| "{}".to_owned(), Value::to_string);
        url.query_pairs_mut().append_pair("q", &q_param);
    }
    url.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_types::{
        ArmourStats, ItemFlags, ModGeneration, StatValue, WaystoneStats, WeaponStats,
    };

    fn make_dicts() -> TradeDictionaries {
        let raw_stats = r##"{
            "result": [
                {
                    "id": "explicit",
                    "entries": [
                        {"id": "explicit.stat_life", "text": "+# to maximum Life"},
                        {"id": "explicit.stat_res", "text": "+#% to Fire Resistance"},
                        {"id": "explicit.stat_phys_local", "text": "#% increased Physical Damage (Local)"}
                    ]
                },
                {
                    "id": "fractured",
                    "entries": [
                        {"id": "fractured.stat_ias", "text": "#% increased Attack Speed"}
                    ]
                },
                {
                    "id": "enchant",
                    "entries": [
                        {
                            "id": "enchant.stat_2954116742",
                            "text": "Allocates #",
                            "option": {"options": [{"id": 7711, "text": "Cooked"}]}
                        }
                    ]
                }
            ]
        }"##;
        TradeDictionaries::from_raw_json(Locale::En, None, Some(raw_stats), None, None).unwrap()
    }

    fn make_base_item(rarity: ItemRarity, category: ItemCategory, base: &str) -> Item {
        Item {
            locale: Locale::En,
            rarity,
            category,
            item_class: String::new(),
            name: None,
            base_type: base.to_owned(),
            item_level: Some(82),
            quality: Some(20),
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
    fn normal_high_ilvl_equipment_suggests_crafting_base_profile() {
        let normal_bow = make_base_item(ItemRarity::Normal, ItemCategory::Bow, "Obliterator Bow");
        assert_eq!(
            suggest_default_profile(&normal_bow),
            SearchProfile::CraftingBase
        );

        let dicts = make_dicts();
        let (filters, _) =
            build_filters_for_profile(&normal_bow, SearchProfile::CraftingBase, "Standard", &dicts);
        assert!(filters.use_base_type);
        assert_eq!(filters.rarity_filter.as_deref(), Some("normal"));
        assert!(filters.ilvl_enabled);

        let query = build_trade_query_json(&normal_bow, &filters, &[]);
        assert_eq!(query["query"]["type"], "Obliterator Bow");
        assert_eq!(
            query["query"]["filters"]["type_filters"]["filters"]["rarity"]["option"],
            "normal"
        );
        assert_eq!(
            query["query"]["filters"]["type_filters"]["filters"]["ilvl"]["min"],
            82
        );
    }

    #[test]
    fn quick_exact_and_broad_profiles_construct_expected_queries() {
        let dicts = make_dicts();
        let mut ring = make_base_item(ItemRarity::Rare, ItemCategory::Ring, "Prismatic Ring");
        ring.name = Some("Rune Loop".to_owned());
        ring.mods = vec![
            StatMod {
                raw_text: "+80 to maximum Life".to_owned(),
                template: "+# to maximum Life".to_owned(),
                kind: ModKind::Explicit,
                generation: Some(ModGeneration::Prefix),
                affix_name: None,
                tier: Some(2),
                rank: None,
                tags: Vec::new(),
                scope: ModScope::Global,
                unscalable: false,
                forgemarked: false,
                values: vec![StatValue::plain(80.0)],
            },
            StatMod {
                raw_text: "+40% to Fire Resistance".to_owned(),
                template: "+#% to Fire Resistance".to_owned(),
                kind: ModKind::Explicit,
                generation: Some(ModGeneration::Suffix),
                affix_name: None,
                tier: Some(1),
                rank: None,
                tags: Vec::new(),
                scope: ModScope::Global,
                unscalable: false,
                forgemarked: false,
                values: vec![StatValue::plain(40.0)],
            },
        ];

        // QuickPrice: uses base type on Ring, 85% min thresholds
        let (quick_f, quick_s) =
            build_filters_for_profile(&ring, SearchProfile::QuickPrice, "Standard", &dicts);
        assert!(quick_f.use_base_type);
        assert_eq!(quick_s[0].min, Some(68.0));
        assert_eq!(quick_s[1].min, Some(34.0));

        // Exact: exact roll values + rarity rare + ilvl
        let (exact_f, exact_s) =
            build_filters_for_profile(&ring, SearchProfile::Exact, "Standard", &dicts);
        assert_eq!(exact_f.rarity_filter.as_deref(), Some("rare"));
        assert!(exact_f.ilvl_enabled);
        assert_eq!(exact_s[0].min, Some(80.0));

        // Broad: drops base_type, uses 75% thresholds
        let (broad_f, broad_s) =
            build_filters_for_profile(&ring, SearchProfile::Broad, "Standard", &dicts);
        assert!(!broad_f.use_base_type);
        assert_eq!(broad_s[0].min, Some(60.0));

        let q = build_trade_query_json(&ring, &quick_f, &quick_s);
        let url_with_id =
            build_browser_trade_url(Locale::En, "Rise of the Abyssal", Some("AbCd123"), &q);
        assert_eq!(
            url_with_id,
            "https://www.pathofexile.com/trade2/search/poe2/Rise%20of%20the%20Abyssal/AbCd123"
        );
        let url_fallback = build_browser_trade_url(Locale::Ru, "Standard", None, &q);
        assert!(
            url_fallback.starts_with("https://ru.pathofexile.com/trade2/search/poe2/Standard?q=")
        );

        let option_stat = ResolvedStatFilter {
            mod_index: 0,
            stat_id: Some("enchant.stat_2954116742".to_owned()),
            option_id: Some(7711),
            text: "Allocates Cooked".to_owned(),
            kind: ModKind::Enchant,
            tier: None,
            enabled: true,
            min: None,
            max: None,
            rolled_value: None,
            roll_min: None,
            roll_max: None,
            is_local: false,
            badge: "ENCH".to_owned(),
        };
        let opt_q = build_trade_query_json(&ring, &quick_f, &[option_stat]);
        assert_eq!(
            opt_q["query"]["stats"][0]["filters"][0]["id"],
            "enchant.stat_2954116742"
        );
        assert_eq!(
            opt_q["query"]["stats"][0]["filters"][0]["value"]["option"],
            7711
        );
    }

    #[test]
    fn builds_waystone_unique_and_armour_weapon_filters() {
        let dicts = make_dicts();

        let mut ws = make_base_item(
            ItemRarity::Rare,
            ItemCategory::Waystone,
            "Waystone (Tier 15)",
        );
        ws.waystone = Some(WaystoneStats {
            tier: Some(15),
            ..Default::default()
        });
        let (ws_f, ws_s) =
            build_filters_for_profile(&ws, SearchProfile::QuickPrice, "Standard", &dicts);
        let ws_q = build_trade_query_json(&ws, &ws_f, &ws_s);
        assert!(ws_q["query"].get("type").is_none());
        assert_eq!(
            ws_q["query"]["filters"]["type_filters"]["filters"]["category"]["option"],
            "map.waystone"
        );
        assert_eq!(
            ws_q["query"]["filters"]["map_filters"]["filters"]["map_tier"]["min"],
            15
        );

        let mut focus = make_base_item(ItemRarity::Unique, ItemCategory::Focus, "Crystal Focus");
        focus.name = Some("The Eternal Spark".to_owned());
        focus.armour = Some(ArmourStats {
            energy_shield: Some(44),
            energy_shield_q20: Some(53),
            ..Default::default()
        });
        let (f_f, f_s) =
            build_filters_for_profile(&focus, SearchProfile::QuickPrice, "Standard", &dicts);
        let f_q = build_trade_query_json(&focus, &f_f, &f_s);
        assert_eq!(f_q["query"]["name"], "The Eternal Spark");
        assert_eq!(f_q["query"]["type"], "Crystal Focus");
        assert_eq!(
            f_q["query"]["filters"]["type_filters"]["filters"]["rarity"]["option"],
            "unique"
        );

        let mut bow = make_base_item(ItemRarity::Rare, ItemCategory::Bow, "Rider Bow");
        bow.weapon = Some(WeaponStats {
            pdps: Some(500.0),
            pdps_q20: Some(600.0),
            total_dps: Some(550.0),
            total_dps_q20: Some(650.0),
            ..Default::default()
        });
        let (b_f, b_s) =
            build_filters_for_profile(&bow, SearchProfile::QuickPrice, "Standard", &dicts);
        assert!(b_f.pdps_enabled);
        let b_q = build_trade_query_json(&bow, &b_f, &b_s);
        assert_eq!(
            b_q["query"]["filters"]["equipment_filters"]["filters"]["pdps"]["min"],
            540.0
        );
    }

    #[test]
    fn builds_trade_price_currency_equivalent_filter() {
        let dicts = make_dicts();
        let ring = make_base_item(ItemRarity::Rare, ItemCategory::Ring, "Prismatic Ring");
        let (mut filters, stats) =
            build_filters_for_profile(&ring, SearchProfile::QuickPrice, "Standard", &dicts);

        // ExaltedEquivalent omits trade_filters for default relative sorting.
        let default_q = build_trade_query_json(&ring, &filters, &stats);
        assert!(default_q["query"]["filters"].get("trade_filters").is_none());

        let expected = [
            (PriceCurrencyFilter::ExaltedOrDivine, "exalted_divine"),
            (PriceCurrencyFilter::Exalted, "exalted"),
            (PriceCurrencyFilter::Divine, "divine"),
            (PriceCurrencyFilter::Chaos, "chaos"),
            (PriceCurrencyFilter::Annul, "annul"),
            (PriceCurrencyFilter::Mirror, "mirror"),
        ];
        for (currency, option_str) in expected {
            filters.price_currency = currency;
            let q = build_trade_query_json(&ring, &filters, &stats);
            assert_eq!(
                q["query"]["filters"]["trade_filters"]["filters"]["price"]["option"],
                option_str
            );
        }
    }
}
