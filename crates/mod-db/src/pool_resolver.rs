//! Maps parsed [`core_types::Item`] metadata to `poe2db.tw` modifier pool slugs and URLs.

use core_types::{Item, ItemCategory, Locale};

/// Resolves the `poe2db.tw` modifier pool slug matching a parsed PoE 2 [`Item`].
#[must_use]
pub fn resolve_pool_slug(item: &Item) -> Option<&'static str> {
    match item.category {
        ItemCategory::Bow => Some("Bows"),
        ItemCategory::Crossbow => Some("Crossbows"),
        ItemCategory::OneHandSword => Some("One_Hand_Swords"),
        ItemCategory::TwoHandSword => Some("Two_Hand_Swords"),
        ItemCategory::OneHandAxe => Some("One_Hand_Axes"),
        ItemCategory::TwoHandAxe => Some("Two_Hand_Axes"),
        ItemCategory::OneHandMace => Some("One_Hand_Maces"),
        ItemCategory::TwoHandMace => Some("Two_Hand_Maces"),
        ItemCategory::Quarterstaff => Some("Quarterstaves"),
        ItemCategory::Spear => Some("Spears"),
        ItemCategory::Flail => Some("Flails"),
        ItemCategory::Claw => Some("Claws"),
        ItemCategory::Dagger => Some("Daggers"),
        ItemCategory::Wand => Some("Wands"),
        ItemCategory::Staff => Some("Staves"),
        ItemCategory::Sceptre => Some("Sceptres"),
        ItemCategory::Talisman => Some("Talismans"),
        ItemCategory::Trap => Some("Traps"),
        ItemCategory::Quiver => Some("Quivers"),
        ItemCategory::BodyArmour => Some(resolve_body_armour_slug(item)),
        ItemCategory::Helmet => Some(resolve_triple_armour_slug(
            item,
            "Helmets_str",
            "Helmets_dex",
            "Helmets_int",
            "Helmets_str_dex",
            "Helmets_str_int",
            "Helmets_dex_int",
        )),
        ItemCategory::Gloves => Some(resolve_triple_armour_slug(
            item,
            "Gloves_str",
            "Gloves_dex",
            "Gloves_int",
            "Gloves_str_dex",
            "Gloves_str_int",
            "Gloves_dex_int",
        )),
        ItemCategory::Boots => Some(resolve_triple_armour_slug(
            item,
            "Boots_str",
            "Boots_dex",
            "Boots_int",
            "Boots_str_dex",
            "Boots_str_int",
            "Boots_dex_int",
        )),
        ItemCategory::Shield => Some(resolve_shield_slug(item)),
        ItemCategory::Buckler => Some("Bucklers"),
        ItemCategory::Focus => Some("Foci"),
        ItemCategory::Amulet => Some("Amulets"),
        ItemCategory::Ring => Some("Rings"),
        ItemCategory::Belt => Some("Belts"),
        ItemCategory::LifeFlask => Some("Life_Flasks"),
        ItemCategory::ManaFlask => Some("Mana_Flasks"),
        ItemCategory::Charm => Some("Charms"),
        ItemCategory::Jewel | ItemCategory::TimelessJewel => Some(resolve_jewel_slug(item)),
        ItemCategory::Waystone => Some("Waystones"),
        ItemCategory::Tablet => Some(resolve_tablet_slug(&item.base_type)),
        ItemCategory::Relic => Some(resolve_relic_slug(&item.base_type)),
        _ => None,
    }
}

/// Returns the browser URL on `poe2db.tw` for a modifier pool slug and locale.
#[must_use]
pub fn poe2db_url(slug: &str, locale: Locale) -> String {
    let lang = match locale {
        Locale::Ru => "ru",
        Locale::En => "us",
    };
    format!("https://poe2db.tw/{lang}/{slug}#ModifiersCalc")
}

/// Maps an overlapping `mod-db` pool slug onto a built-in Regex generator category slug when one exists.
#[must_use]
pub fn regex_category_for_pool(slug: &str) -> Option<&'static str> {
    if slug == "Waystones" {
        return Some("waystone");
    }
    if slug.ends_with("_Tablet") {
        return Some("tablet");
    }
    if slug.ends_with("_Relic") {
        return Some("relic");
    }
    match slug {
        "Ruby" | "Emerald" | "Sapphire" | "Diamond" | "Time-Lost_Ruby" | "Time-Lost_Emerald"
        | "Time-Lost_Sapphire" | "Time-Lost_Diamond" => Some("jewel"),
        "Belts" => Some("belt"),
        "Rings" => Some("ring"),
        "Amulets" => Some("amulet"),
        _ => None,
    }
}

fn defence_flags(item: &Item) -> (bool, bool, bool) {
    let (mut has_ar, mut has_ev, mut has_es) = item
        .armour
        .as_ref()
        .map(|a| {
            (
                a.armour.is_some_and(|v| v > 0),
                a.evasion.is_some_and(|v| v > 0),
                a.energy_shield.is_some_and(|v| v > 0),
            )
        })
        .unwrap_or((false, false, false));

    if !(has_ar || has_ev || has_es)
        && let Some(req) = &item.requirements
    {
        has_ar = req.str.is_some_and(|v| v > 0);
        has_ev = req.dex.is_some_and(|v| v > 0);
        has_es = req.int.is_some_and(|v| v > 0);
    }
    (has_ar, has_ev, has_es)
}

fn resolve_body_armour_slug(item: &Item) -> &'static str {
    match defence_flags(item) {
        (true, true, true) => "Body_Armours_str_dex_int",
        (true, true, false) => "Body_Armours_str_dex",
        (true, false, true) => "Body_Armours_str_int",
        (false, true, true) => "Body_Armours_dex_int",
        (true, false, false) => "Body_Armours_str",
        (false, true, false) => "Body_Armours_dex",
        (false, false, true) => "Body_Armours_int",
        (false, false, false) => "Body_Armours_str",
    }
}

fn resolve_triple_armour_slug(
    item: &Item,
    str_slug: &'static str,
    dex_slug: &'static str,
    int_slug: &'static str,
    str_dex_slug: &'static str,
    str_int_slug: &'static str,
    dex_int_slug: &'static str,
) -> &'static str {
    let flags = match defence_flags(item) {
        (true, true, true) => item
            .requirements
            .map(|r| {
                (
                    r.str.is_some_and(|v| v > 0),
                    r.dex.is_some_and(|v| v > 0),
                    r.int.is_some_and(|v| v > 0),
                )
            })
            .unwrap_or((true, true, false)),
        other => other,
    };

    match flags {
        (true, true, false) | (true, true, true) => str_dex_slug,
        (true, false, true) => str_int_slug,
        (false, true, true) => dex_int_slug,
        (true, false, false) => str_slug,
        (false, true, false) => dex_slug,
        (false, false, true) => int_slug,
        (false, false, false) => str_slug,
    }
}

fn resolve_shield_slug(item: &Item) -> &'static str {
    let (_, has_ev, has_es) = defence_flags(item);
    if has_ev {
        "Targes"
    } else if has_es {
        "Crest_Shields"
    } else {
        "Tower_Shields"
    }
}

fn resolve_jewel_slug(item: &Item) -> &'static str {
    let lower = item.base_type.to_lowercase();
    let is_timeless = item.category == ItemCategory::TimelessJewel
        || lower.contains("time-lost")
        || lower.contains("затерян")
        || lower.contains("вневремен");

    let is_diamond = lower.contains("diamond") || lower.contains("алмаз");
    let is_emerald = lower.contains("emerald") || lower.contains("изумруд");
    let is_sapphire = lower.contains("sapphire") || lower.contains("сапфир");

    if is_timeless {
        if is_diamond {
            "Time-Lost_Diamond"
        } else if is_emerald {
            "Time-Lost_Emerald"
        } else if is_sapphire {
            "Time-Lost_Sapphire"
        } else {
            "Time-Lost_Ruby"
        }
    } else if is_diamond {
        "Diamond"
    } else if is_emerald {
        "Emerald"
    } else if is_sapphire {
        "Sapphire"
    } else {
        "Ruby"
    }
}

fn resolve_tablet_slug(base_type: &str) -> &'static str {
    let lower = base_type.to_lowercase();
    if lower.contains("breach") || lower.contains("разлом") {
        "Breach_Tablet"
    } else if lower.contains("delirium") || lower.contains("делириум") {
        "Delirium_Tablet"
    } else if lower.contains("expedition") || lower.contains("экспедиц") {
        "Expedition_Tablet"
    } else if lower.contains("ritual") || lower.contains("ритуал") {
        "Ritual_Tablet"
    } else if lower.contains("overseer") || lower.contains("надзирател") {
        "Overseer_Tablet"
    } else if lower.contains("abyss") || lower.contains("бездн") {
        "Abyss_Tablet"
    } else if lower.contains("temple") || lower.contains("храм") {
        "Temple_Tablet"
    } else {
        "Irradiated_Tablet"
    }
}

fn resolve_relic_slug(base_type: &str) -> &'static str {
    let lower = base_type.to_lowercase();
    if lower.contains("amphora") || lower.contains("амфора") {
        "Amphora_Relic"
    } else if lower.contains("coffer") || lower.contains("ларец") || lower.contains("сундуч")
    {
        "Coffer_Relic"
    } else if lower.contains("incense") || lower.contains("благовон") || lower.contains("кадиль")
    {
        "Incense_Relic"
    } else if lower.contains("seal") || lower.contains("печат") {
        "Seal_Relic"
    } else if lower.contains("tapestry") || lower.contains("гобелен") {
        "Tapestry_Relic"
    } else if lower.contains("vase") || lower.contains("ваза") {
        "Vase_Relic"
    } else {
        "Urn_Relic"
    }
}
