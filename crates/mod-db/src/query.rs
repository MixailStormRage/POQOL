//! Modifier pool querying, affix slot accounting, `mod_group` blocking, and approximate weight computation.

use std::collections::{BTreeMap, BTreeSet, HashSet};

use core_types::{Item, ItemCategory, Locale, ModGeneration, ModKind, StatMod};

use crate::schema::{ItemModPool, ModAffix, ModDatabaseData, ModRecord, ModSource};

/// Prefix and suffix slot usage summary for an inspected item or empty base.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct AffixSlots {
    pub prefixes_used: usize,
    pub prefixes_max: usize,
    pub suffixes_used: usize,
    pub suffixes_max: usize,
    /// `true` when slot counts were inferred without `Ctrl+Alt+C` advanced descriptions.
    pub slots_estimated: bool,
}

impl AffixSlots {
    /// Number of open prefix slots remaining.
    #[must_use]
    pub const fn prefixes_free(self) -> usize {
        self.prefixes_max.saturating_sub(self.prefixes_used)
    }

    /// Number of open suffix slots remaining.
    #[must_use]
    pub const fn suffixes_free(self) -> usize {
        self.suffixes_max.saturating_sub(self.suffixes_used)
    }
}

/// Filter parameters controlling modifier matching, source selection, tags, and search.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ModFilter {
    pub ilvl: Option<u16>,
    pub filter_by_ilvl: bool,
    pub sources: Vec<ModSource>,
    pub required_tag: Option<String>,
    pub search: String,
    pub hide_blocked_groups: bool,
}

/// Single unlocked tier within a [`ModFamilyView`].
#[derive(Debug, Clone, PartialEq)]
pub struct TierView {
    pub tier: u16,
    pub ilvl: u16,
    pub weight: u32,
    pub name: String,
    pub text: String,
}

/// Grouped view of one `(affix, source, mod_group)` family available in the inspected pool.
#[derive(Debug, Clone, PartialEq)]
pub struct ModFamilyView {
    pub mod_group: String,
    pub affix: ModAffix,
    pub source: ModSource,
    pub display_text: String,
    pub regex_fragment: String,
    pub best_tier: u16,
    pub best_ilvl: u16,
    pub total_weight: u32,
    /// Approximate relative roll share within unblocked `Base` prefixes/suffixes separately.
    pub approx_chance_pct: Option<f32>,
    pub tags: Vec<String>,
    pub blocked_by_item: bool,
    pub tiers: Vec<TierView>,
}

/// Query response returned to the Mods / Craft tab controller.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolQueryResult {
    pub pool_slug: String,
    pub pool_label: String,
    pub slots: AffixSlots,
    pub blocked_groups: HashSet<String>,
    pub available_tags: Vec<String>,
    pub prefixes: Vec<ModFamilyView>,
    pub suffixes: Vec<ModFamilyView>,
    pub corrupted_implicits: Vec<ModFamilyView>,
    pub total_base_prefix_weight: u32,
    pub total_base_suffix_weight: u32,
}

pub(crate) fn query_pool_inner(
    data: &ModDatabaseData,
    pool: &ItemModPool,
    item: Option<&Item>,
    filter: &ModFilter,
    locale: Locale,
) -> PoolQueryResult {
    let blocked_groups = item
        .map(|it| match_item_mod_groups(data, pool, it))
        .unwrap_or_default();
    let slots = compute_affix_slots(data, pool, item, &blocked_groups);

    let effective_ilvl = if filter.filter_by_ilvl {
        filter.ilvl.or_else(|| {
            item.and_then(|it| it.item_level)
                .map(|l| l.min(u32::from(u16::MAX)) as u16)
        })
    } else {
        None
    };

    let mut available_tags_set: BTreeSet<String> = BTreeSet::new();
    type FamilyGroupKey = (ModAffix, ModSource, String);
    type FamilyMember<'a> = (&'a ModRecord, u16, u32);
    let mut grouped: BTreeMap<FamilyGroupKey, Vec<FamilyMember<'_>>> = BTreeMap::new();

    for entry in &pool.entries {
        let Some(rec) = data.mods.get(entry.mod_idx as usize) else {
            continue;
        };
        for tag in &rec.tags {
            if !tag.is_empty() {
                available_tags_set.insert(tag.clone());
            }
        }
        if !filter.sources.is_empty() && !filter.sources.contains(&rec.source) {
            continue;
        }
        if let Some(max_ilvl) = effective_ilvl
            && rec.ilvl > max_ilvl
        {
            continue;
        }
        grouped
            .entry((rec.affix, rec.source, rec.mod_group.clone()))
            .or_default()
            .push((rec, entry.tier, entry.weight));
    }

    let search_lower = filter.search.trim().to_lowercase();
    let req_tag_lower = filter
        .required_tag
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_lowercase);

    let mut total_base_prefix_weight = 0u32;
    let mut total_base_suffix_weight = 0u32;
    let mut families = Vec::with_capacity(grouped.len());

    for ((affix, source, mod_group), mut members) in grouped {
        // Highest tier (`T1`, lowest number) first; tie-break by ilvl descending.
        members.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.ilvl.cmp(&a.0.ilvl)));

        let blocked = blocked_groups.contains(&mod_group);
        let mut family_tags: BTreeSet<String> = BTreeSet::new();
        let mut total_weight = 0u32;
        let mut tiers = Vec::with_capacity(members.len());

        for &(rec, tier, weight) in &members {
            total_weight = total_weight.saturating_add(weight);
            for t in &rec.tags {
                family_tags.insert(t.clone());
            }
            tiers.push(TierView {
                tier,
                ilvl: rec.ilvl,
                weight,
                name: rec.name(locale).to_owned(),
                text: rec.text(locale).to_owned(),
            });
        }

        if source == ModSource::Base && !blocked {
            match affix {
                ModAffix::Prefix => {
                    total_base_prefix_weight =
                        total_base_prefix_weight.saturating_add(total_weight);
                }
                ModAffix::Suffix => {
                    total_base_suffix_weight =
                        total_base_suffix_weight.saturating_add(total_weight);
                }
                ModAffix::CorruptedImplicit => {}
            }
        }

        if let Some(ref tag_q) = req_tag_lower
            && !family_tags.iter().any(|t| t.eq_ignore_ascii_case(tag_q))
        {
            continue;
        }
        if filter.hide_blocked_groups && blocked {
            continue;
        }

        let top = members[0].0;
        let display_text = top.text(locale).to_owned();
        let regex_fragment = top.regex(locale).to_owned();
        let tags: Vec<String> = family_tags.into_iter().collect();

        if !search_lower.is_empty() {
            let matches_search = display_text.to_lowercase().contains(&search_lower)
                || mod_group.to_lowercase().contains(&search_lower)
                || top.name(locale).to_lowercase().contains(&search_lower)
                || tags
                    .iter()
                    .any(|t| t.to_lowercase().contains(&search_lower));
            if !matches_search {
                continue;
            }
        }

        families.push(ModFamilyView {
            mod_group,
            affix,
            source,
            display_text,
            regex_fragment,
            best_tier: members[0].1,
            best_ilvl: top.ilvl,
            total_weight,
            approx_chance_pct: None,
            tags,
            blocked_by_item: blocked,
            tiers,
        });
    }

    let mut prefixes = Vec::new();
    let mut suffixes = Vec::new();
    let mut corrupted_implicits = Vec::new();

    for mut fam in families {
        if fam.source == ModSource::Base && !fam.blocked_by_item && fam.total_weight > 0 {
            let denom = match fam.affix {
                ModAffix::Prefix => total_base_prefix_weight,
                ModAffix::Suffix => total_base_suffix_weight,
                ModAffix::CorruptedImplicit => 0,
            };
            if denom > 0 {
                fam.approx_chance_pct = Some((fam.total_weight as f32 / denom as f32) * 100.0);
            }
        }
        match fam.affix {
            ModAffix::Prefix => prefixes.push(fam),
            ModAffix::Suffix => suffixes.push(fam),
            ModAffix::CorruptedImplicit => corrupted_implicits.push(fam),
        }
    }

    let sort_families = |list: &mut Vec<ModFamilyView>| {
        list.sort_by(|a, b| {
            a.blocked_by_item
                .cmp(&b.blocked_by_item)
                .then_with(|| b.total_weight.cmp(&a.total_weight))
                .then_with(|| a.display_text.cmp(&b.display_text))
        });
    };
    sort_families(&mut prefixes);
    sort_families(&mut suffixes);
    sort_families(&mut corrupted_implicits);

    PoolQueryResult {
        pool_slug: pool.slug.clone(),
        pool_label: pool.label(locale).to_owned(),
        slots,
        blocked_groups,
        available_tags: available_tags_set.into_iter().collect(),
        prefixes,
        suffixes,
        corrupted_implicits,
        total_base_prefix_weight,
        total_base_suffix_weight,
    }
}

fn max_affixes_for_item(item: Option<&Item>) -> (usize, usize) {
    match item.map(|i| i.category) {
        Some(ItemCategory::Jewel | ItemCategory::TimelessJewel) => (2, 2),
        Some(
            ItemCategory::LifeFlask
            | ItemCategory::ManaFlask
            | ItemCategory::Charm
            | ItemCategory::Tablet
            | ItemCategory::Relic,
        ) => (1, 1),
        _ => (3, 3),
    }
}

fn compute_affix_slots(
    data: &ModDatabaseData,
    pool: &ItemModPool,
    item: Option<&Item>,
    matched_groups: &HashSet<String>,
) -> AffixSlots {
    let (prefixes_max, suffixes_max) = max_affixes_for_item(item);
    let Some(item) = item else {
        return AffixSlots {
            prefixes_used: 0,
            prefixes_max,
            suffixes_used: 0,
            suffixes_max,
            slots_estimated: false,
        };
    };

    let explicit_mods: Vec<&StatMod> = item
        .mods
        .iter()
        .filter(|m| {
            !matches!(
                m.kind,
                ModKind::Implicit | ModKind::Enchant | ModKind::Augment | ModKind::Skill
            )
        })
        .collect();

    let has_explicit_gens = explicit_mods.iter().any(|m| {
        matches!(
            m.generation,
            Some(ModGeneration::Prefix | ModGeneration::Suffix)
        )
    });

    if item.has_advanced_mod_desc || has_explicit_gens {
        let mut seen_prefix = HashSet::new();
        let mut seen_suffix = HashSet::new();
        let mut ungrouped_prefix = 0usize;
        let mut ungrouped_suffix = 0usize;

        for m in explicit_mods {
            match m.generation {
                Some(ModGeneration::Prefix) => {
                    if let Some(ref name) = m.affix_name {
                        seen_prefix.insert((name.to_lowercase(), m.tier));
                    } else {
                        ungrouped_prefix += 1;
                    }
                }
                Some(ModGeneration::Suffix) => {
                    if let Some(ref name) = m.affix_name {
                        seen_suffix.insert((name.to_lowercase(), m.tier));
                    } else {
                        ungrouped_suffix += 1;
                    }
                }
                _ => {}
            }
        }

        return AffixSlots {
            prefixes_used: seen_prefix.len() + ungrouped_prefix,
            prefixes_max,
            suffixes_used: seen_suffix.len() + ungrouped_suffix,
            suffixes_max,
            slots_estimated: false,
        };
    }

    // Fallback when item was copied via plain Ctrl+C without Alt advanced mod breakdown.
    let mut inferred_prefixes = HashSet::new();
    let mut inferred_suffixes = HashSet::new();
    for entry in &pool.entries {
        if let Some(rec) = data.mods.get(entry.mod_idx as usize)
            && matched_groups.contains(&rec.mod_group)
        {
            match rec.affix {
                ModAffix::Prefix => {
                    inferred_prefixes.insert(&rec.mod_group);
                }
                ModAffix::Suffix => {
                    inferred_suffixes.insert(&rec.mod_group);
                }
                ModAffix::CorruptedImplicit => {}
            }
        }
    }

    AffixSlots {
        prefixes_used: inferred_prefixes.len().min(prefixes_max),
        prefixes_max,
        suffixes_used: inferred_suffixes.len().min(suffixes_max),
        suffixes_max,
        slots_estimated: !explicit_mods.is_empty(),
    }
}

fn match_item_mod_groups(
    data: &ModDatabaseData,
    pool: &ItemModPool,
    item: &Item,
) -> HashSet<String> {
    let mut matched = HashSet::new();

    for m in &item.mods {
        if matches!(
            m.kind,
            ModKind::Implicit | ModKind::Enchant | ModKind::Augment | ModKind::Skill
        ) {
            continue;
        }

        let desired_affix = match m.generation {
            Some(ModGeneration::Prefix) => Some(ModAffix::Prefix),
            Some(ModGeneration::Suffix) => Some(ModAffix::Suffix),
            _ => None,
        };

        // Pass 1: exact localized affix name match (`affix_name` vs `name_en` / `name_ru`).
        if let Some(ref affix_name) = m.affix_name {
            let needle = affix_name.trim().to_lowercase();
            if !needle.is_empty() {
                let mut found_by_name = false;
                for entry in &pool.entries {
                    let Some(rec) = data.mods.get(entry.mod_idx as usize) else {
                        continue;
                    };
                    if let Some(want) = desired_affix
                        && rec.affix != want
                    {
                        continue;
                    }
                    if rec.name_en.trim().eq_ignore_ascii_case(&needle)
                        || rec.name_ru.trim().to_lowercase() == needle
                    {
                        matched.insert(rec.mod_group.clone());
                        found_by_name = true;
                    }
                }
                if found_by_name {
                    continue;
                }
            }
        }

        // Pass 2: normalized line-template fallback (`template` vs `template_en` / `template_ru`).
        let norm_item_tpl = normalize_template_for_match(&m.template);
        if norm_item_tpl.is_empty() {
            continue;
        }

        for entry in &pool.entries {
            let Some(rec) = data.mods.get(entry.mod_idx as usize) else {
                continue;
            };
            if let Some(want) = desired_affix
                && rec.affix != want
            {
                continue;
            }
            if template_matches_any_line(&rec.template_en, &norm_item_tpl)
                || template_matches_any_line(&rec.template_ru, &norm_item_tpl)
            {
                matched.insert(rec.mod_group.clone());
            }
        }
    }

    matched
}

fn template_matches_any_line(rec_template: &str, norm_item_tpl: &str) -> bool {
    if rec_template.is_empty() {
        return false;
    }
    rec_template
        .lines()
        .any(|line| normalize_template_for_match(line) == norm_item_tpl)
}

/// Normalizes a modifier template into lowercase with unified `#` placeholders and collapsed spaces.
#[must_use]
pub fn normalize_template_for_match(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.trim().chars().collect();
    let mut i = 0usize;
    let mut prev_space = false;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '#' {
            while i < chars.len() && chars[i] == '#' {
                i += 1;
            }
            out.push('#');
            prev_space = false;
            continue;
        }
        if ch == '(' {
            // Collapse parenthesized numeric ranges `(10-20)` / `(10—20)` when present.
            if let Some(close) = chars[i + 1..].iter().position(|&c| c == ')') {
                let inner: String = chars[i + 1..=i + close].iter().collect();
                if inner.chars().any(|c| c.is_ascii_digit()) {
                    out.push('#');
                    i = i + close + 2;
                    prev_space = false;
                    continue;
                }
            }
        }
        if ch.is_ascii_digit() {
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            out.push('#');
            prev_space = false;
            continue;
        }
        if ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
            i += 1;
            continue;
        }
        if ch == '+'
            && (i + 1 < chars.len() && (chars[i + 1] == '#' || chars[i + 1].is_ascii_digit()))
        {
            i += 1;
            continue;
        }
        for lc in ch.to_lowercase() {
            out.push(lc);
        }
        prev_space = false;
        i += 1;
    }

    out.trim().to_owned()
}
