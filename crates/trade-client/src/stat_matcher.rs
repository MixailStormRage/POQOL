//! Links parsed [`StatMod`] lines from `item-parser` to official PoE 2 Trade API `stat_id`s
//! (including `(Local)`/`(Global)` scope disambiguation and discrete option stats like `Allocates #`).

use core_types::{ModKind, ModScope, StatMod};

use crate::data_cache::{
    TradeDictionaries, TradeStatEntry, normalize_stat_text, strip_scope_suffix,
};

/// Normalizes a modifier template into a canonical lookup key:
/// - trims surrounding whitespace and collapses internal spaces
/// - lowercases and folds `ё` -> `е`
/// - strips an optional leading `+` before `#` (`"+#% ..."` -> `"#% ..."`)
#[must_use]
pub fn normalize_stat_key(text: &str) -> String {
    normalize_stat_text(strip_scope_suffix(text))
}

/// Maps a [`ModKind`] to its preferred Trade2 `/api/trade2/data/stats` group ID.
#[must_use]
pub const fn preferred_group(kind: ModKind) -> &'static str {
    match kind {
        ModKind::Explicit | ModKind::Skill => "explicit",
        ModKind::Implicit => "implicit",
        ModKind::Enchant => "enchant",
        ModKind::Augment => "rune",
        ModKind::Fractured => "fractured",
        ModKind::Desecrated => "desecrated",
        ModKind::Crafted => "crafted",
        ModKind::Sanctum => "sanctum",
        ModKind::Veiled => "veiled",
    }
}

/// Attempts to resolve `stat_mod` to `(stat_id, optional_option_id)` using [`TradeDictionaries`].
#[must_use]
pub fn match_mod_to_stat(
    stat_mod: &StatMod,
    dicts: &TradeDictionaries,
) -> Option<(String, Option<u32>)> {
    // 1. Check option-based mods like "Allocates Cooked" -> "Allocates #" with option "Cooked".
    if let Some(res) = try_match_option_stat(stat_mod, dicts) {
        return Some(res);
    }

    let primary = preferred_group(stat_mod.kind);
    let mut candidate_groups = Vec::with_capacity(9);
    candidate_groups.push(primary);
    for g in [
        "explicit",
        "implicit",
        "enchant",
        "rune",
        "fractured",
        "desecrated",
        "crafted",
        "sanctum",
    ] {
        if g != primary {
            candidate_groups.push(g);
        }
    }

    let raw_trimmed = strip_scope_suffix(&stat_mod.template).trim();
    let norm_key = normalize_stat_key(raw_trimmed);
    let plus_stripped_exact = raw_trimmed
        .strip_prefix("+#")
        .map(|rest| format!("#{rest}"));

    for group in candidate_groups {
        // Prefer exact match in the group first.
        if let Some(entry) = find_best_in_group(
            dicts,
            group,
            raw_trimmed,
            &norm_key,
            plus_stripped_exact.as_deref(),
            stat_mod.scope,
        ) {
            return Some((entry.id.clone(), None));
        }
    }

    None
}

fn find_best_in_group<'a>(
    dicts: &'a TradeDictionaries,
    group: &str,
    exact_text: &str,
    norm_key: &str,
    plus_stripped: Option<&str>,
    scope: ModScope,
) -> Option<&'a TradeStatEntry> {
    let entries = dicts.stats_by_group.get(group)?;

    if let Some(indices) = dicts
        .exact_stats
        .get(&(group.to_owned(), exact_text.to_owned()))
    {
        return pick_by_scope(entries, indices, scope);
    }

    if let Some(alt_exact) = plus_stripped
        && let Some(indices) = dicts
            .exact_stats
            .get(&(group.to_owned(), alt_exact.to_owned()))
    {
        return pick_by_scope(entries, indices, scope);
    }

    if let Some(indices) = dicts
        .normalized_stats
        .get(&(group.to_owned(), norm_key.to_owned()))
    {
        return pick_by_scope(entries, indices, scope);
    }

    None
}

fn pick_by_scope<'a>(
    entries: &'a [TradeStatEntry],
    indices: &[usize],
    scope: ModScope,
) -> Option<&'a TradeStatEntry> {
    if indices.is_empty() {
        return None;
    }

    let want_local = scope == ModScope::Local;
    if let Some(&idx) = indices.iter().find(|&&i| {
        entries
            .get(i)
            .is_some_and(|e| is_local_entry(&e.text) == want_local)
    }) {
        return entries.get(idx);
    }

    indices.first().and_then(|&i| entries.get(i))
}

fn is_local_entry(text: &str) -> bool {
    let lower = text.trim().to_ascii_lowercase();
    lower.ends_with("(local)")
        || text.trim().ends_with("(локальный)")
        || text.trim().ends_with("(локальное)")
}

fn try_match_option_stat(
    stat_mod: &StatMod,
    dicts: &TradeDictionaries,
) -> Option<(String, Option<u32>)> {
    let trimmed = stat_mod.raw_text.trim();
    let (template_key, option_name) = if let Some(rest) = trimmed.strip_prefix("Allocates ") {
        ("Allocates #", rest.trim())
    } else if let Some(rest) = trimmed.strip_prefix("Дарует умение ") {
        ("Дарует умение #", rest.trim())
    } else {
        let rest = trimmed.strip_prefix("Присваивает ")?;
        ("Присваивает #", rest.trim())
    };

    let norm_tpl = normalize_stat_key(template_key);
    let primary = preferred_group(stat_mod.kind);

    for group in [primary, "enchant", "explicit", "implicit"] {
        let Some(entries) = dicts.stats_by_group.get(group) else {
            continue;
        };
        let Some(indices) = dicts
            .normalized_stats
            .get(&(group.to_owned(), norm_tpl.clone()))
        else {
            continue;
        };
        for &idx in indices {
            if let Some(entry) = entries.get(idx)
                && let Some(opt) = entry.options.iter().find(|o| {
                    o.text.eq_ignore_ascii_case(option_name)
                        || normalize_stat_key(&o.text) == normalize_stat_key(option_name)
                })
            {
                return Some((entry.id.clone(), Some(opt.id)));
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_types::{Locale, ModGeneration, StatValue};

    fn sample_dicts() -> TradeDictionaries {
        let raw_stats = r##"{
            "result": [
                {
                    "id": "explicit",
                    "entries": [
                        {"id": "explicit.stat_3299347043", "text": "+# to maximum Life"},
                        {"id": "explicit.stat_1509134228", "text": "#% increased Physical Damage (Local)"},
                        {"id": "explicit.stat_1310194496", "text": "#% increased Physical Damage"},
                        {"id": "explicit.stat_3299347043_ru", "text": "# к максимуму здоровья"},
                        {"id": "explicit.stat_local_ru", "text": "#% увеличение физического урона (локальный)"},
                        {"id": "explicit.stat_global_ru", "text": "#% увеличение физического урона"}
                    ]
                },
                {
                    "id": "implicit",
                    "entries": [
                        {"id": "implicit.stat_2901986750", "text": "+#% to all Elemental Resistances"}
                    ]
                },
                {
                    "id": "fractured",
                    "entries": [
                        {"id": "fractured.stat_210067635", "text": "#% increased Attack Speed"}
                    ]
                },
                {
                    "id": "desecrated",
                    "entries": [
                        {"id": "desecrated.stat_4220027924", "text": "+#% to Fire and Chaos Resistances"}
                    ]
                },
                {
                    "id": "rune",
                    "entries": [
                        {"id": "rune.stat_1509134228", "text": "#% increased Physical Damage"}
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

        TradeDictionaries::from_raw_json(Locale::En, None, Some(raw_stats), None, None)
            .expect("parse stats")
    }

    fn mk_mod(raw: &str, tpl: &str, kind: ModKind, scope: ModScope) -> StatMod {
        StatMod {
            raw_text: raw.to_owned(),
            template: tpl.to_owned(),
            kind,
            generation: Some(ModGeneration::Prefix),
            affix_name: None,
            tier: Some(1),
            rank: None,
            tags: Vec::new(),
            scope,
            unscalable: false,
            forgemarked: false,
            values: vec![StatValue::plain(10.0)],
        }
    }

    #[test]
    fn matches_en_and_ru_mods_across_buckets_and_scopes() {
        let dicts = sample_dicts();

        // Explicit EN
        let life = mk_mod(
            "+90 to maximum Life",
            "+# to maximum Life",
            ModKind::Explicit,
            ModScope::Global,
        );
        assert_eq!(
            match_mod_to_stat(&life, &dicts),
            Some(("explicit.stat_3299347043".to_owned(), None))
        );

        // Local vs Global disambiguation (EN)
        let phys_local = mk_mod(
            "173% increased Physical Damage",
            "#% increased Physical Damage",
            ModKind::Explicit,
            ModScope::Local,
        );
        assert_eq!(
            match_mod_to_stat(&phys_local, &dicts),
            Some(("explicit.stat_1509134228".to_owned(), None))
        );
        let phys_global = mk_mod(
            "17% increased Physical Damage",
            "#% increased Physical Damage",
            ModKind::Explicit,
            ModScope::Global,
        );
        assert_eq!(
            match_mod_to_stat(&phys_global, &dicts),
            Some(("explicit.stat_1310194496".to_owned(), None))
        );

        // RU explicit + Local disambiguation
        let ru_life = mk_mod(
            "+66 к максимуму здоровья",
            "+# к максимуму здоровья",
            ModKind::Explicit,
            ModScope::Global,
        );
        assert_eq!(
            match_mod_to_stat(&ru_life, &dicts),
            Some(("explicit.stat_3299347043_ru".to_owned(), None))
        );
        let ru_phys = mk_mod(
            "172% увеличение физического урона",
            "#% увеличение физического урона",
            ModKind::Explicit,
            ModScope::Local,
        );
        assert_eq!(
            match_mod_to_stat(&ru_phys, &dicts),
            Some(("explicit.stat_local_ru".to_owned(), None))
        );

        // Implicit, Fractured, Desecrated, Rune
        let imp = mk_mod(
            "+10% to all Elemental Resistances",
            "+#% to all Elemental Resistances",
            ModKind::Implicit,
            ModScope::Global,
        );
        assert_eq!(
            match_mod_to_stat(&imp, &dicts),
            Some(("implicit.stat_2901986750".to_owned(), None))
        );
        let frac = mk_mod(
            "25% increased Attack Speed",
            "#% increased Attack Speed",
            ModKind::Fractured,
            ModScope::Local,
        );
        assert_eq!(
            match_mod_to_stat(&frac, &dicts),
            Some(("fractured.stat_210067635".to_owned(), None))
        );
        let desc = mk_mod(
            "+17% to Fire and Chaos Resistances",
            "+#% to Fire and Chaos Resistances",
            ModKind::Desecrated,
            ModScope::Global,
        );
        assert_eq!(
            match_mod_to_stat(&desc, &dicts),
            Some(("desecrated.stat_4220027924".to_owned(), None))
        );
        let rune = mk_mod(
            "36% increased Physical Damage",
            "#% increased Physical Damage",
            ModKind::Augment,
            ModScope::Local,
        );
        assert_eq!(
            match_mod_to_stat(&rune, &dicts),
            Some(("rune.stat_1509134228".to_owned(), None))
        );

        // Enchant with discrete option
        let enc = mk_mod(
            "Allocates Cooked",
            "Allocates Cooked",
            ModKind::Enchant,
            ModScope::Global,
        );
        assert_eq!(
            match_mod_to_stat(&enc, &dicts),
            Some(("enchant.stat_2954116742".to_owned(), Some(7711)))
        );
    }
}
