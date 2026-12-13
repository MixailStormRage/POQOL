//! Clipboard item text parser for Path of Exile 2 (EN and RU clients) built with `winnow`.

pub mod category;
pub mod locale_strings;
pub mod q20;
pub mod winnow_parsers;

use core_types::{
    Item, ItemCategory, ItemFlags, ItemRarity, ModKind, ModScope, SocketInfo, StatMod,
    WaystoneStats,
};
use thiserror::Error;

use crate::category::classify_item;
use crate::locale_strings::{ClientStrings, detect_strings};
use crate::q20::{annotate_mod_scopes, compute_armour_q20, compute_weapon_dps};
use crate::winnow_parsers::{
    DamageElement, clean_markup, parse_damage_range, parse_elemental_damage_list,
    parse_leading_f64, parse_leading_i32, parse_leading_u32, parse_mod_header,
    parse_parenthesized_number, parse_requirements, parse_stack_size, parse_stat_line_values,
    parse_unidentified, parse_uses_remaining,
};

const SECTION_SEPARATOR: &str = "--------";

const SUFFIX_TAGS: &[(&str, ModKind, bool)] = &[
    (" (added rune)", ModKind::Augment, false),
    (" (rune)", ModKind::Augment, false),
    (" (enchant)", ModKind::Enchant, false),
    (" (implicit)", ModKind::Implicit, false),
    (" (fractured)", ModKind::Fractured, false),
    (" (desecrated)", ModKind::Desecrated, false),
    (" (crafted)", ModKind::Crafted, false),
    (" (forgemarked)", ModKind::Explicit, true),
    (" (scourge)", ModKind::Enchant, false),
];

/// Errors returned while parsing clipboard item text.
#[derive(Debug, Error)]
pub enum ParseError {
    #[error("clipboard text is empty")]
    EmptyInput,
    #[error("unrecognized item language or missing PoE 2 header")]
    UnsupportedFormat,
    #[error("malformed item header: {0}")]
    InvalidHeader(String),
}

/// Parses raw clipboard text produced by `Ctrl+Alt+C` or `Ctrl+C` in Path of Exile 2 (EN or RU).
pub fn parse_item(raw: &str) -> Result<Item, ParseError> {
    if raw.trim().is_empty() {
        return Err(ParseError::EmptyInput);
    }

    // Clean ZWSP (used for inline gem icons), BOM, and normalize CRLF -> LF.
    let normalized = raw
        .replace(['\u{200b}', '\u{feff}'], "")
        .replace("\r\n", "\n")
        .replace('\r', "\n");

    let mut sections = split_sections(&normalized);
    if sections.is_empty() {
        return Err(ParseError::EmptyInput);
    }

    let cs = detect_strings(&sections[0]).ok_or(ParseError::UnsupportedFormat)?;

    let mut flags = ItemFlags::default();

    // Handle "You cannot use this item. Its stats will be ignored" warning splitting section 0.
    if sections.len() >= 2 && sections[0].last().copied() == Some(cs.cannot_use_item) {
        flags.cannot_use = true;
        sections[0].pop();
        let prefix = sections.remove(0);
        let mut merged = prefix;
        merged.extend(sections[0].iter().copied());
        sections[0] = merged;
    }

    let header = sections.remove(0);
    let (item_class, rarity, mut name, mut base_type) = parse_header(&header, cs)?;

    let mut item = Item {
        locale: cs.locale,
        rarity,
        category: ItemCategory::Unknown,
        item_class,
        name: None,
        base_type: String::new(),
        item_level: None,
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
        flags,
        corrupted: false,
        price_note: None,
        has_advanced_mod_desc: false,
        mods: Vec::new(),
        raw_text: raw.to_owned(),
    };

    // First pass over sections to detect Unidentified before cleaning Superior/Exceptional prefixes.
    let mut consumed = vec![false; sections.len()];
    for (idx, sec) in sections.iter().enumerate() {
        if sec.len() == 1
            && let Some(unid_tier) = parse_unidentified(sec[0], cs)
        {
            item.flags.unidentified = true;
            item.flags.unidentified_tier = unid_tier;
            consumed[idx] = true;
            break;
        }
    }

    if item.rarity == ItemRarity::Normal || item.flags.unidentified {
        base_type = cs.strip_quality_prefix(&base_type).to_owned();
        if let Some(ref mut n) = name {
            *n = cs.strip_quality_prefix(n).to_owned();
        }
    }

    item.name = name;
    item.base_type = base_type;
    item.category = classify_item(&item.item_class, item.rarity, &item.base_type);

    // Extract level from Uncut Gem base name (e.g. "Uncut Skill Gem (Level 19)")
    if matches!(
        item.category,
        ItemCategory::UncutSkillGem | ItemCategory::UncutSpiritGem | ItemCategory::UncutSupportGem
    ) {
        item.gem_level = parse_parenthesized_number(&item.base_type);
    }

    // Extract tier from Waystone base name (e.g. "Waystone (Tier 15)" / "Путевой камень (Ур. 15)")
    if item.category == ItemCategory::Waystone
        && let Some(tier) = parse_parenthesized_number(&item.base_type)
    {
        item.waystone
            .get_or_insert_with(WaystoneStats::default)
            .tier = Some(tier);
    }

    // Second pass: consume structured metadata & property sections.
    for (idx, sec) in sections.iter().enumerate() {
        if consumed[idx] {
            continue;
        }
        if parse_structured_section(sec, cs, &mut item) {
            consumed[idx] = true;
        }
    }

    // Third pass: parse remaining candidate sections as modifiers (advanced or simple).
    let allow_equipment_mods = matches!(
        item.rarity,
        ItemRarity::Normal | ItemRarity::Magic | ItemRarity::Rare | ItemRarity::Unique
    ) && !item.category.is_gem();

    let remaining_indices: Vec<usize> = (0..sections.len())
        .filter(|&i| !consumed[i])
        .filter(|&i| !is_help_text_section(&sections[i]))
        .collect();

    if allow_equipment_mods {
        parse_modifier_sections(&sections, &remaining_indices, cs, &mut item);
    }

    // Sync summary flags from parsed mods.
    for stat_mod in &item.mods {
        match stat_mod.kind {
            ModKind::Fractured => item.flags.fractured = true,
            ModKind::Desecrated | ModKind::Veiled => item.flags.desecrated = true,
            _ => {}
        }
        if stat_mod.forgemarked {
            item.flags.forgemarked = true;
        }
    }
    item.corrupted = item.flags.corrupted || item.flags.twice_corrupted || item.flags.unmodifiable;

    // Annotate Local vs Global scopes and compute DPS / Q20 projections.
    annotate_mod_scopes(item.category, &mut item.mods);
    if let Some(ref mut weapon) = item.weapon {
        compute_weapon_dps(weapon, item.quality, &item.flags);
    }
    if let Some(ref mut armour) = item.armour {
        compute_armour_q20(armour, item.quality, &item.flags);
    }

    Ok(item)
}

fn split_sections(text: &str) -> Vec<Vec<&str>> {
    let mut sections: Vec<Vec<&str>> = Vec::new();
    let mut current: Vec<&str> = Vec::new();

    for raw_line in text.lines() {
        let line = raw_line.trim_end();
        if line == SECTION_SEPARATOR {
            if !current.is_empty() {
                sections.push(std::mem::take(&mut current));
            }
        } else if !line.trim().is_empty() {
            current.push(line);
        }
    }
    if !current.is_empty() {
        sections.push(current);
    }

    sections
}

fn parse_header(
    section: &[&str],
    cs: &ClientStrings,
) -> Result<(String, ItemRarity, Option<String>, String), ParseError> {
    let mut idx = 0;

    let item_class = if let Some(line) = section.get(idx)
        && let Some(cls) = line.strip_prefix(cs.item_class)
    {
        idx += 1;
        cls.trim().to_owned()
    } else {
        // Meta Skill Gems in PoE 2 omit `Item Class:` and start directly with `Rarity: Gem`.
        String::new()
    };

    let rarity = if let Some(line) = section.get(idx)
        && let Some(val) = line.strip_prefix(cs.rarity)
    {
        idx += 1;
        cs.parse_rarity(val)
    } else {
        return Err(ParseError::InvalidHeader(
            "missing Rarity / Редкость line".to_owned(),
        ));
    };

    let first_name_line = section
        .get(idx)
        .map(|s| clean_markup(s))
        .filter(|s| !s.is_empty())
        .ok_or_else(|| ParseError::InvalidHeader("missing item name/base line".to_owned()))?;
    idx += 1;

    let second_name_line = section
        .get(idx)
        .map(|s| clean_markup(s))
        .filter(|s| !s.is_empty());

    let (name, base_type) = match second_name_line {
        Some(base) => (Some(first_name_line), base),
        None => (None, first_name_line),
    };

    let effective_class = if item_class.is_empty() && rarity == ItemRarity::Gem {
        "Meta Gems".to_owned()
    } else {
        item_class
    };

    Ok((effective_class, rarity, name, base_type))
}

fn parse_structured_section(section: &[&str], cs: &ClientStrings, item: &mut Item) -> bool {
    if section.is_empty() {
        return true;
    }

    // Single-line flag & note sections
    if section.len() == 1 {
        let line = section[0].trim();
        if line == cs.corrupted {
            item.flags.corrupted = true;
            return true;
        }
        if line == cs.double_corrupted {
            item.flags.corrupted = true;
            item.flags.twice_corrupted = true;
            return true;
        }
        if line == cs.unmodifiable {
            item.flags.corrupted = true;
            item.flags.unmodifiable = true;
            return true;
        }
        if line == cs.mirrored {
            item.flags.mirrored = true;
            return true;
        }
        if line == cs.sanctified {
            item.flags.sanctified = true;
            return true;
        }
        if line == cs.fractured_item {
            item.flags.fractured = true;
            return true;
        }
        if line == cs.forgemarked_item {
            item.flags.forgemarked = true;
            return true;
        }
        if line == cs.foil_unique {
            item.flags.foil = true;
            return true;
        }
        if line == cs.synthesised_item {
            item.flags.synthesised = true;
            return true;
        }
        if let Some(note) = line.strip_prefix(cs.price_note) {
            item.price_note = Some(note.trim().to_owned());
            return true;
        }
        if let Some(ilvl) = line
            .strip_prefix(cs.item_level)
            .or_else(|| line.strip_prefix(cs.corpse_level))
            && let Some(val) = parse_leading_u32(ilvl)
        {
            item.item_level = Some(val);
            return true;
        }
        if let Some(sockets_str) = line.strip_prefix(cs.sockets) {
            item.sockets = Some(parse_sockets(sockets_str));
            return true;
        }
        if let Some(stack_str) = line.strip_prefix(cs.stack_size)
            && let Some(stack) = parse_stack_size(stack_str)
        {
            item.stack_size = Some(stack);
            return true;
        }
        if let Some(slots_str) = line.strip_prefix(cs.charm_slots)
            && let Some(slots) = parse_leading_u32(slots_str)
        {
            item.charm_slots = Some(slots);
            return true;
        }
        if line.starts_with(cs.timeless_radius) {
            return true;
        }
        if parse_quality_line(line, cs, item) {
            return true;
        }
    }

    // Requirements section (may have 2 lines on Skill Gems, e.g. weapon types on line 2)
    if section[0].starts_with(cs.requires) {
        if let Some(req) = parse_requirements(section[0], cs) {
            item.requirements = Some(req);
        }
        return true;
    }

    // Grants Skill section (e.g. "Grants Skill: Level 20 Chaos Bolt" / "Grants Skill: Raise Shield")
    if section.iter().all(|l| l.starts_with(cs.grants_skill)) {
        for &line in section {
            let (template, values) = parse_stat_line_values(line);
            item.mods.push(StatMod {
                raw_text: line.to_owned(),
                template,
                kind: ModKind::Skill,
                generation: None,
                affix_name: None,
                tier: None,
                rank: None,
                tags: Vec::new(),
                scope: ModScope::Global,
                unscalable: false,
                forgemarked: false,
                values,
            });
        }
        return true;
    }

    // Item Level inside a multi-line section (rare fallback)
    if section
        .iter()
        .all(|l| l.starts_with(cs.item_level) || l.starts_with(cs.corpse_level))
    {
        for &line in section {
            if let Some(rest) = line
                .strip_prefix(cs.item_level)
                .or_else(|| line.strip_prefix(cs.corpse_level))
                && let Some(val) = parse_leading_u32(rest)
            {
                item.item_level = Some(val);
            }
        }
        return true;
    }

    // Waystone properties section
    if try_parse_waystone_section(section, cs, item) {
        return true;
    }

    // Weapon properties section
    if try_parse_weapon_section(section, cs, item) {
        return true;
    }

    // Armour / Shield / Focus properties section
    if try_parse_armour_section(section, cs, item) {
        return true;
    }

    // Gem properties section (Level, Reservation, Quality, etc.)
    if item.category.is_gem() && try_parse_gem_section(section, cs, item) {
        return true;
    }

    // Flask / Charm properties section
    if section
        .iter()
        .any(|l| l.starts_with(cs.flask_charges_prefix))
    {
        for &line in section {
            parse_quality_line(line, cs, item);
        }
        return true;
    }

    // Area Level / Trial Coin section (Djinn Barya, Inscribed Ultimatum, Logbook)
    if section
        .iter()
        .any(|l| l.starts_with(cs.area_level) || l.starts_with(cs.number_of_trials))
    {
        for &line in section {
            if let Some(rest) = line.strip_prefix(cs.area_level) {
                item.area_level = parse_leading_u32(rest);
            } else if let Some(rest) = line.strip_prefix(cs.number_of_trials) {
                item.number_of_trials = parse_leading_u32(rest);
            }
        }
        return true;
    }

    // Standalone multi-line catalyst quality section on jewellery
    if section.iter().any(|l| is_quality_prefix(l, cs)) && section.len() <= 2 {
        let mut parsed = false;
        for &line in section {
            if parse_quality_line(line, cs, item) {
                parsed = true;
            }
        }
        if parsed {
            return true;
        }
    }

    false
}

fn parse_sockets(raw: &str) -> SocketInfo {
    let trimmed = raw.trim();
    let mut augment_sockets = 0u32;
    let mut gem_sockets = 0u32;

    for token in trimmed.split(|c: char| c.is_whitespace() || c == '-') {
        if token.is_empty() {
            continue;
        }
        if token.eq_ignore_ascii_case("S") {
            augment_sockets += 1;
        } else if matches!(token, "G" | "R" | "B" | "W" | "A") {
            gem_sockets += 1;
        }
    }

    SocketInfo {
        augment_sockets,
        gem_sockets,
        raw: trimmed.to_owned(),
    }
}

fn is_quality_prefix(line: &str, cs: &ClientStrings) -> bool {
    let word = cs.quality.split(':').next().unwrap_or(cs.quality);
    line.starts_with(cs.quality)
        || (line.starts_with(word) && line[word.len()..].trim_start().starts_with('('))
}

fn parse_quality_line(line: &str, cs: &ClientStrings, item: &mut Item) -> bool {
    if !is_quality_prefix(line, cs) {
        return false;
    }
    let Some((lhs, rhs)) = line.split_once(':') else {
        return false;
    };

    if let Some(q) = parse_leading_u32(rhs) {
        item.quality = Some(q);
    }

    // Extract optional catalyst quality type, e.g. "Quality (Life Modifiers)"
    if let (Some(open), Some(close)) = (lhs.find('('), lhs.rfind(')'))
        && close > open + 1
    {
        item.quality_type = Some(lhs[open + 1..close].trim().to_owned());
    }

    true
}

fn try_parse_waystone_section(section: &[&str], cs: &ClientStrings, item: &mut Item) -> bool {
    let mut ws = item.waystone.clone().unwrap_or_default();
    let mut matched = false;

    for &line in section {
        if let Some(rest) = line.strip_prefix(cs.waystone_tier) {
            ws.tier = parse_leading_u32(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.waystone_revives) {
            ws.revives = parse_leading_u32(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.waystone_pack_size) {
            ws.pack_size = parse_leading_i32(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.waystone_magic_monsters) {
            ws.magic_monsters = parse_leading_i32(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.waystone_rare_monsters) {
            ws.rare_monsters = parse_leading_i32(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.waystone_drop_chance) {
            ws.waystone_drop_chance = parse_leading_i32(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.waystone_item_rarity) {
            ws.item_rarity = parse_leading_i32(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.waystone_monster_rarity) {
            ws.monster_rarity = parse_leading_i32(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.waystone_effectiveness) {
            ws.monster_effectiveness = parse_leading_i32(rest);
            matched = true;
        }
    }

    if matched {
        for &line in section {
            parse_quality_line(line, cs, item);
        }
        item.waystone = Some(ws);
    }

    matched
}

fn try_parse_weapon_section(section: &[&str], cs: &ClientStrings, item: &mut Item) -> bool {
    let mut weapon = item.weapon.clone().unwrap_or_default();
    let mut matched = false;
    let mut elem_sum = 0.0f64;
    let mut saw_elemental = false;

    for &line in section {
        if let Some(rest) = line.strip_prefix(cs.physical_damage) {
            weapon.physical = parse_damage_range(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.elemental_damage) {
            for (range, elem) in parse_elemental_damage_list(rest) {
                elem_sum += range.average();
                saw_elemental = true;
                match elem {
                    Some(DamageElement::Fire) => weapon.fire = Some(range),
                    Some(DamageElement::Cold) => weapon.cold = Some(range),
                    Some(DamageElement::Lightning) => weapon.lightning = Some(range),
                    Some(DamageElement::Chaos) => weapon.chaos = Some(range),
                    None => {}
                }
            }
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.fire_damage) {
            if let Some(range) = parse_damage_range(rest) {
                weapon.fire = Some(range);
                elem_sum += range.average();
                saw_elemental = true;
            }
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.cold_damage) {
            if let Some(range) = parse_damage_range(rest) {
                weapon.cold = Some(range);
                elem_sum += range.average();
                saw_elemental = true;
            }
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.lightning_damage) {
            if let Some(range) = parse_damage_range(rest) {
                weapon.lightning = Some(range);
                elem_sum += range.average();
                saw_elemental = true;
            }
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.chaos_damage) {
            weapon.chaos = parse_damage_range(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.crit_chance) {
            weapon.crit_chance = parse_leading_f64(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.attack_speed) {
            weapon.attacks_per_second = parse_leading_f64(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.reload_time) {
            weapon.reload_time = parse_leading_f64(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.spirit) {
            weapon.spirit = parse_leading_u32(rest);
            matched = true;
        }
    }

    if matched {
        if saw_elemental {
            weapon.elemental_avg = Some(elem_sum);
        }
        for &line in section {
            parse_quality_line(line, cs, item);
        }
        item.weapon = Some(weapon);
    }

    matched
}

fn try_parse_armour_section(section: &[&str], cs: &ClientStrings, item: &mut Item) -> bool {
    let mut armour = item.armour.clone().unwrap_or_default();
    let mut matched = false;

    for &line in section {
        if let Some(rest) = line.strip_prefix(cs.armour) {
            armour.armour = parse_leading_u32(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.evasion) {
            armour.evasion = parse_leading_u32(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.energy_shield) {
            armour.energy_shield = parse_leading_u32(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.runic_ward) {
            armour.runic_ward = parse_leading_u32(rest);
            matched = true;
        } else if let Some(rest) = line.strip_prefix(cs.block_chance) {
            armour.block_chance = parse_leading_u32(rest);
            matched = true;
        }
    }

    if matched {
        for &line in section {
            parse_quality_line(line, cs, item);
        }
        item.armour = Some(armour);
    }

    matched
}

fn try_parse_gem_section(section: &[&str], cs: &ClientStrings, item: &mut Item) -> bool {
    let mut matched = false;
    for &line in section {
        if let Some(rest) = line.strip_prefix(cs.gem_level) {
            item.gem_level = parse_leading_u32(rest);
            matched = true;
        } else if parse_quality_line(line, cs, item) {
            matched = true;
        }
    }
    matched
}

fn is_advanced_header_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with('{') && trimmed.ends_with('}')
}

fn has_explicit_suffix_tag(line: &str) -> bool {
    SUFFIX_TAGS
        .iter()
        .any(|(suffix, _, _)| line.ends_with(suffix))
}

fn strip_stat_decorations<'a>(
    line: &'a str,
    cs: &ClientStrings,
) -> (&'a str, Option<ModKind>, bool, bool) {
    let mut text = line.trim();
    let mut tag_kind = None;
    let mut forgemarked = false;
    let mut unscalable = false;

    if let Some(stripped) = text.strip_suffix(cs.unscalable_value) {
        text = stripped.trim_end();
        unscalable = true;
    }

    for &(suffix, kind, is_forgemarked) in SUFFIX_TAGS {
        if let Some(stripped) = text.strip_suffix(suffix) {
            text = stripped.trim_end();
            tag_kind = Some(kind);
            if is_forgemarked {
                forgemarked = true;
            }
            break;
        }
    }

    // Also handle `— Unscalable Value` appearing before a suffix tag if ever reordered.
    if let Some(stripped) = text.strip_suffix(cs.unscalable_value) {
        text = stripped.trim_end();
        unscalable = true;
    }

    (text, tag_kind, forgemarked, unscalable)
}

fn parse_modifier_sections(
    sections: &[Vec<&str>],
    candidate_indices: &[usize],
    cs: &ClientStrings,
    item: &mut Item,
) {
    let any_advanced = candidate_indices
        .iter()
        .any(|&idx| sections[idx].iter().any(|l| is_advanced_header_line(l)));
    if any_advanced {
        item.has_advanced_mod_desc = true;
    }

    // Track untagged plain sections for `Ctrl+C` (non-advanced) mode.
    let mut plain_sections: Vec<usize> = Vec::new();

    for &idx in candidate_indices {
        let sec = &sections[idx];

        if sec.iter().any(|l| is_advanced_header_line(l)) {
            parse_advanced_mod_section(sec, cs, item);
        } else if sec.iter().any(|l| has_explicit_suffix_tag(l)) {
            parse_tagged_mod_section(sec, cs, item);
        } else if !any_advanced {
            plain_sections.push(idx);
        }
        // In advanced mode (`Ctrl+Alt+C`), any remaining untagged section (e.g. Unique flavor text)
        // is intentionally ignored.
    }

    if !any_advanced && !plain_sections.is_empty() {
        // For Unique items in simple `Ctrl+C` mode, drop trailing flavor text when there are
        // multiple untagged sections and the last section looks like narrative flavor text.
        if item.rarity == ItemRarity::Unique
            && plain_sections.len() >= 2
            && let Some(&last_idx) = plain_sections.last()
            && looks_like_flavor_text(&sections[last_idx])
        {
            plain_sections.pop();
        }

        // If 2 plain sections remain on a Magic/Rare/Unique item (e.g. implicit + explicit),
        // treat the first as Implicit and the second as Explicit/Sanctum.
        let implicit_first = plain_sections.len() >= 2 && item.rarity != ItemRarity::Normal;

        for (pos, &sec_idx) in plain_sections.iter().enumerate() {
            let default_kind = if item.rarity == ItemRarity::Normal || (implicit_first && pos == 0)
            {
                ModKind::Implicit
            } else if item.category == ItemCategory::Relic {
                ModKind::Sanctum
            } else {
                ModKind::Explicit
            };

            for &line in &sections[sec_idx] {
                if let Some(uses) = parse_uses_remaining(line) {
                    item.uses_remaining = Some(uses);
                }

                let (clean, tag_kind, forgemarked, unscalable) = strip_stat_decorations(line, cs);
                let kind = if clean == cs.veiled_prefix || clean == cs.veiled_suffix {
                    ModKind::Veiled
                } else {
                    tag_kind.unwrap_or(default_kind)
                };
                let (template, values) = parse_stat_line_values(clean);

                item.mods.push(StatMod {
                    raw_text: clean.to_owned(),
                    template,
                    kind,
                    generation: None,
                    affix_name: None,
                    tier: None,
                    rank: None,
                    tags: Vec::new(),
                    scope: ModScope::Global,
                    unscalable,
                    forgemarked,
                    values,
                });
            }
        }
    }
}

fn parse_advanced_mod_section(section: &[&str], cs: &ClientStrings, item: &mut Item) {
    let mut current_header = None;

    for &line in section {
        if is_advanced_header_line(line) {
            current_header = parse_mod_header(line, cs);
            continue;
        }

        if let Some(uses) = parse_uses_remaining(line) {
            item.uses_remaining = Some(uses);
        }

        let (clean, suffix_kind, suffix_forgemarked, unscalable) = strip_stat_decorations(line, cs);
        let (template, values) = parse_stat_line_values(clean);

        let mut kind = if clean == cs.veiled_prefix || clean == cs.veiled_suffix {
            ModKind::Veiled
        } else {
            suffix_kind
                .or_else(|| current_header.as_ref().and_then(|h| h.kind_override))
                .unwrap_or(ModKind::Explicit)
        };

        if item.category == ItemCategory::Relic && kind == ModKind::Explicit {
            kind = ModKind::Sanctum;
        }

        let (generation, affix_name, tier, rank, tags, header_forgemarked) =
            if let Some(ref hdr) = current_header {
                (
                    hdr.generation,
                    hdr.affix_name.clone(),
                    hdr.tier,
                    hdr.rank,
                    hdr.tags.clone(),
                    hdr.forgemarked,
                )
            } else {
                (None, None, None, None, Vec::new(), false)
            };

        item.mods.push(StatMod {
            raw_text: clean.to_owned(),
            template,
            kind,
            generation,
            affix_name,
            tier,
            rank,
            tags,
            scope: ModScope::Global,
            unscalable,
            forgemarked: suffix_forgemarked || header_forgemarked,
            values,
        });
    }
}

fn parse_tagged_mod_section(section: &[&str], cs: &ClientStrings, item: &mut Item) {
    for &line in section {
        if let Some(uses) = parse_uses_remaining(line) {
            item.uses_remaining = Some(uses);
        }

        let (clean, tag_kind, forgemarked, unscalable) = strip_stat_decorations(line, cs);
        let mut kind = if clean == cs.veiled_prefix || clean == cs.veiled_suffix {
            ModKind::Veiled
        } else {
            tag_kind.unwrap_or(ModKind::Explicit)
        };
        if item.category == ItemCategory::Relic && kind == ModKind::Explicit {
            kind = ModKind::Sanctum;
        }

        let (template, values) = parse_stat_line_values(clean);
        item.mods.push(StatMod {
            raw_text: clean.to_owned(),
            template,
            kind,
            generation: None,
            affix_name: None,
            tier: None,
            rank: None,
            tags: Vec::new(),
            scope: ModScope::Global,
            unscalable,
            forgemarked,
            values,
        });
    }
}

fn is_help_text_section(section: &[&str]) -> bool {
    if section.is_empty() {
        return true;
    }
    let first = section[0].trim();
    const HELP_PREFIXES: &[&str] = &[
        "Can be used in a ",
        "Right Click to ",
        "Right-click to ",
        "Place into ",
        "Place one or more ",
        "Place this item ",
        "Used automatically when ",
        "Shift click to unstack",
        "Socket this into ",
        "Combine this with ",
        "Можно использовать ",
        "Нажмите ПКМ",
        "Поместите ",
        "Используется автоматически",
        "Удерживайте Shift",
    ];
    HELP_PREFIXES.iter().any(|p| first.starts_with(p))
}

fn looks_like_flavor_text(section: &[&str]) -> bool {
    // Flavor text on Unique items has no numeric stats and no +/- modifiers.
    section.iter().all(|line| {
        let trimmed = line.trim();
        !trimmed.chars().any(|c| c.is_ascii_digit()) && !trimmed.starts_with(['+', '-'])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_input() {
        let err = parse_item("   ").expect_err("empty text should fail");
        assert!(matches!(err, ParseError::EmptyInput));
    }

    #[test]
    fn rejects_non_item_text() {
        let err = parse_item("Hello world from clipboard").expect_err("plain text should fail");
        assert!(matches!(err, ParseError::UnsupportedFormat));
    }
}
