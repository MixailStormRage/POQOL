use core_types::{ItemCategory, ItemRarity, Locale, ModGeneration, ModKind, ModScope, StatValue};
use item_parser::parse_item;

const EN_RARE_CROSSBOW: &str =
    include_str!("../../../tests/fixtures/en_rare_crossbow_advanced.txt");
const EN_RARE_BODY_ARMOUR: &str =
    include_str!("../../../tests/fixtures/en_rare_body_armour_advanced.txt");
const EN_RARE_AMULET: &str =
    include_str!("../../../tests/fixtures/en_rare_amulet_fractured_desecrated.txt");
const EN_UNIQUE_FOCUS: &str = include_str!("../../../tests/fixtures/en_unique_focus.txt");
const EN_RARE_WAYSTONE: &str = include_str!("../../../tests/fixtures/en_rare_waystone.txt");
const EN_RARE_TABLET: &str = include_str!("../../../tests/fixtures/en_rare_tablet.txt");
const EN_UNCUT_SKILL_GEM: &str = include_str!("../../../tests/fixtures/en_uncut_skill_gem.txt");
const EN_META_SKILL_GEM: &str = include_str!("../../../tests/fixtures/en_meta_skill_gem_zwsp.txt");
const EN_MAGIC_CHARM: &str = include_str!("../../../tests/fixtures/en_magic_charm.txt");
const EN_MAGIC_RELIC: &str = include_str!("../../../tests/fixtures/en_magic_relic_simple.txt");
const EN_CURRENCY_DIVINE: &str = include_str!("../../../tests/fixtures/en_currency_divine.txt");
const EN_FORGEMARKED_SPEAR: &str =
    include_str!("../../../tests/fixtures/en_forgemarked_spear_simple.txt");

const RU_RARE_BOW: &str = include_str!("../../../tests/fixtures/ru_rare_bow_advanced.txt");
const RU_RARE_ARMOUR: &str = include_str!("../../../tests/fixtures/ru_rare_armour_advanced.txt");
const RU_RARE_RING: &str = include_str!("../../../tests/fixtures/ru_rare_ring_simple.txt");
const RU_RARE_WAYSTONE: &str =
    include_str!("../../../tests/fixtures/ru_rare_waystone_advanced.txt");
const RU_RARE_TABLET: &str = include_str!("../../../tests/fixtures/ru_rare_tablet_simple.txt");
const RU_UNCUT_SKILL_GEM: &str = include_str!("../../../tests/fixtures/ru_uncut_skill_gem.txt");
const RU_CURRENCY_RUNE: &str = include_str!("../../../tests/fixtures/ru_currency_rune.txt");
const RU_NORMAL_SHIELD: &str =
    include_str!("../../../tests/fixtures/ru_normal_shield_sanctified.txt");

#[test]
fn parses_en_rare_crossbow_with_runes_fractured_desecrated_and_dps() {
    let item = parse_item(EN_RARE_CROSSBOW).expect("parse EN rare crossbow");
    assert_eq!(item.locale, Locale::En);
    assert_eq!(item.rarity, ItemRarity::Rare);
    assert_eq!(item.category, ItemCategory::Crossbow);
    assert_eq!(item.name.as_deref(), Some("Dragon Core"));
    assert_eq!(item.base_type, "Siege Crossbow");
    assert_eq!(item.item_level, Some(82));
    assert_eq!(item.quality, Some(29));
    assert!(item.has_advanced_mod_desc);
    assert!(item.flags.fractured);
    assert!(item.flags.desecrated);
    assert!(!item.corrupted);

    let sockets = item.sockets.as_ref().expect("sockets");
    assert_eq!(sockets.augment_sockets, 2);
    assert_eq!(sockets.gem_sockets, 0);

    let req = item.requirements.expect("requirements");
    assert_eq!(req.level, Some(79));
    assert_eq!(req.str, Some(89));
    assert_eq!(req.dex, Some(89));
    assert_eq!(req.int, None);

    let w = item.weapon.as_ref().expect("weapon stats");
    assert_eq!(w.physical.unwrap().min, 414.0);
    assert_eq!(w.physical.unwrap().max, 1043.0);
    assert_eq!(w.attacks_per_second, Some(2.07));
    assert_eq!(w.crit_chance, Some(5.0));
    assert_eq!(w.reload_time, Some(0.6));
    // (414 + 1043) / 2 * 2.07 = 728.5 * 2.07 = 1507.995 -> 1508.0
    assert_eq!(w.pdps, Some(1508.0));
    // Quality is already 29% >= 20%, so Q20 keeps 29%.
    assert_eq!(w.pdps_q20, Some(1508.0));

    assert!(item.mods.iter().any(|m| m.kind == ModKind::Augment));
    assert!(item.mods.iter().any(|m| m.kind == ModKind::Implicit));
    assert!(
        item.mods
            .iter()
            .any(|m| m.kind == ModKind::Desecrated && m.scope == ModScope::Local)
    );
    assert!(
        item.mods
            .iter()
            .any(|m| m.kind == ModKind::Fractured && m.generation == Some(ModGeneration::Suffix))
    );
    assert!(
        item.mods
            .iter()
            .any(|m| m.affix_name.as_deref() == Some("Merciless")
                && m.tier == Some(1)
                && m.scope == ModScope::Local)
    );
    assert!(
        item.mods.iter().any(
            |m| m.affix_name.as_deref() == Some("of the Sniper") && m.scope == ModScope::Global
        )
    );
}

#[test]
fn parses_en_rare_body_armour_and_projects_q20() {
    let item = parse_item(EN_RARE_BODY_ARMOUR).expect("parse EN body armour");
    assert_eq!(item.category, ItemCategory::BodyArmour);
    assert_eq!(item.quality, Some(10));
    assert_eq!(item.item_level, Some(80));
    assert_eq!(item.price_note.as_deref(), Some("~b/o 10 divine"));
    assert_eq!(item.sockets.as_ref().unwrap().augment_sockets, 3);
    assert!(item.flags.desecrated);

    let a = item.armour.as_ref().expect("armour stats");
    assert_eq!(a.armour, Some(2819));
    // 2819 * 1.2 / 1.1 = 3075.27 -> 3075
    assert_eq!(a.armour_q20, Some(3075));

    // Reversed range 48(50-46) should be normalized to [46.0, 50.0].
    let bleed_mod = item
        .mods
        .iter()
        .find(|m| m.template.contains("Bleeding"))
        .expect("bleeding mod");
    assert_eq!(
        bleed_mod.values,
        vec![StatValue::with_range(48.0, 46.0, 50.0)]
    );
}

#[test]
fn parses_en_rare_amulet_with_enchant_fractured_and_desecrated_headers() {
    let item = parse_item(EN_RARE_AMULET).expect("parse EN amulet");
    assert_eq!(item.category, ItemCategory::Amulet);
    assert_eq!(item.prefix_count(), 3);
    assert_eq!(item.suffix_count(), 3);
    assert!(item.flags.fractured);
    assert!(item.flags.desecrated);

    assert!(
        item.mods
            .iter()
            .any(|m| m.kind == ModKind::Enchant && m.raw_text == "Allocates Cooked")
    );
    assert!(item.mods.iter().any(|m| m.kind == ModKind::Implicit));
    assert!(item.mods.iter().any(|m| m.kind == ModKind::Fractured
        && m.affix_name.as_deref() == Some("of the Ice")
        && m.tier == Some(2)));
    assert!(item.mods.iter().any(|m| m.kind == ModKind::Desecrated
        && m.affix_name.as_deref() == Some("of Amanamu")
        && m.tier == Some(1)));
}

#[test]
fn parses_en_unique_focus_ignoring_flavor_text() {
    let item = parse_item(EN_UNIQUE_FOCUS).expect("parse EN unique focus");
    assert_eq!(item.rarity, ItemRarity::Unique);
    assert_eq!(item.category, ItemCategory::Focus);
    assert_eq!(item.name.as_deref(), Some("The Eternal Spark"));
    assert_eq!(item.base_type, "Crystal Focus");
    assert_eq!(item.armour.as_ref().unwrap().energy_shield, Some(44));
    assert_eq!(item.mods.len(), 5);
    assert!(
        item.mods
            .iter()
            .all(|m| m.generation == Some(ModGeneration::Unique))
    );
}

#[test]
fn parses_en_rare_waystone_with_all_properties_and_unscalable() {
    let item = parse_item(EN_RARE_WAYSTONE).expect("parse EN waystone");
    assert_eq!(item.category, ItemCategory::Waystone);
    assert!(item.corrupted);

    let ws = item.waystone.as_ref().expect("waystone stats");
    assert_eq!(ws.tier, Some(16));
    assert_eq!(ws.revives, Some(0));
    assert_eq!(ws.pack_size, Some(20));
    assert_eq!(ws.magic_monsters, Some(30));
    assert_eq!(ws.rare_monsters, Some(71));
    assert_eq!(ws.waystone_drop_chance, Some(90));
    assert_eq!(ws.item_rarity, Some(17));
    assert_eq!(ws.monster_rarity, Some(32));
    assert_eq!(ws.monster_effectiveness, Some(45));

    let temp_chains = item
        .mods
        .iter()
        .find(|m| m.raw_text.contains("Temporal Chains"))
        .expect("temporal chains mod");
    assert!(temp_chains.unscalable);
    assert_eq!(
        temp_chains.raw_text,
        "Players are periodically Cursed with Temporal Chains"
    );
}

#[test]
fn parses_en_tablet_uses_corrupted_and_note() {
    let item = parse_item(EN_RARE_TABLET).expect("parse EN tablet");
    assert_eq!(item.category, ItemCategory::Tablet);
    assert_eq!(item.uses_remaining, Some(17));
    assert!(item.corrupted);
    assert_eq!(item.price_note.as_deref(), Some("~b/o 1 exalted"));
    assert_eq!(item.prefix_count(), 2);
    assert_eq!(item.suffix_count(), 2);
}

#[test]
fn parses_en_uncut_and_meta_gems_with_zwsp() {
    let uncut = parse_item(EN_UNCUT_SKILL_GEM).expect("parse EN uncut skill gem");
    assert_eq!(uncut.rarity, ItemRarity::Currency);
    assert_eq!(uncut.category, ItemCategory::UncutSkillGem);
    assert_eq!(uncut.gem_level, Some(19));

    let meta = parse_item(EN_META_SKILL_GEM).expect("parse EN meta skill gem");
    assert_eq!(meta.rarity, ItemRarity::Gem);
    assert_eq!(meta.category, ItemCategory::MetaGem);
    assert_eq!(meta.base_type, "Mirage Archer");
    assert_eq!(meta.gem_level, Some(14));
    assert_eq!(meta.sockets.as_ref().unwrap().gem_sockets, 4);
}

#[test]
fn parses_en_charm_relic_currency_and_forgemarked_spear() {
    let charm = parse_item(EN_MAGIC_CHARM).expect("parse EN charm");
    assert_eq!(charm.category, ItemCategory::Charm);
    assert_eq!(charm.rarity, ItemRarity::Magic);
    assert_eq!(charm.quality, Some(14));
    assert_eq!(charm.mods.len(), 3);

    let relic = parse_item(EN_MAGIC_RELIC).expect("parse EN relic");
    assert_eq!(relic.category, ItemCategory::Relic);
    assert_eq!(relic.mods.len(), 2);
    assert!(relic.mods.iter().all(|m| m.kind == ModKind::Sanctum));

    let divine = parse_item(EN_CURRENCY_DIVINE).expect("parse EN currency");
    assert_eq!(divine.category, ItemCategory::Currency);
    assert_eq!(divine.base_type, "Divine Orb");
    let stack = divine.stack_size.expect("stack size");
    assert_eq!(stack.count, 1245);
    assert_eq!(stack.max, 20);

    let spear = parse_item(EN_FORGEMARKED_SPEAR).expect("parse EN forgemarked spear");
    assert_eq!(spear.category, ItemCategory::Spear);
    assert!(spear.flags.forgemarked);
    assert!(!spear.has_advanced_mod_desc);
    assert!(spear.mods.iter().any(|m| m.kind == ModKind::Augment));
    assert!(spear.mods.iter().any(|m| m.kind == ModKind::Skill));
    assert!(
        spear
            .mods
            .iter()
            .any(|m| m.forgemarked && m.scope == ModScope::Local)
    );
}

#[test]
fn parses_ru_rare_bow_advanced_with_q20_fractured_desecrated() {
    let item = parse_item(RU_RARE_BOW).expect("parse RU bow");
    assert_eq!(item.locale, Locale::Ru);
    assert_eq!(item.rarity, ItemRarity::Rare);
    assert_eq!(item.category, ItemCategory::Bow);
    assert_eq!(item.name.as_deref(), Some("Буря Забвения"));
    assert_eq!(item.base_type, "Лук-истребитель");
    assert_eq!(item.quality, Some(14));
    assert_eq!(item.item_level, Some(82));
    assert!(item.has_advanced_mod_desc);
    assert!(item.flags.fractured);
    assert!(item.flags.desecrated);

    let req = item.requirements.expect("RU requirements");
    assert_eq!(req.level, Some(78));
    assert_eq!(req.dex, Some(163));

    let w = item.weapon.as_ref().expect("RU weapon stats");
    // phys avg = (280 + 520)/2 = 400; aps = 1.3 -> pdps = 520.0
    assert_eq!(w.pdps, Some(520.0));
    // fire avg = (45 + 90)/2 = 67.5; aps = 1.3 -> edps = 87.75
    assert_eq!(w.edps, Some(87.75));
    assert_eq!(w.total_dps, Some(607.75));
    // Q20 projection from Q14: 520 * 1.2 / 1.14 = 547.37
    assert_eq!(w.pdps_q20, Some(547.37));
    assert_eq!(w.total_dps_q20, Some(635.12));

    assert!(item.mods.iter().any(|m| m.kind == ModKind::Fractured
        && m.generation == Some(ModGeneration::Prefix)
        && m.scope == ModScope::Local));
    assert!(item.mods.iter().any(|m| m.kind == ModKind::Desecrated
        && m.generation == Some(ModGeneration::Prefix)
        && m.scope == ModScope::Local));
}

#[test]
fn parses_ru_armour_ring_waystone_tablet_gem_rune_and_sanctified_shield() {
    let armour = parse_item(RU_RARE_ARMOUR).expect("parse RU armour");
    assert_eq!(armour.category, ItemCategory::BodyArmour);
    assert_eq!(armour.price_note.as_deref(), Some("~b/o 5 divine"));
    let a = armour.armour.as_ref().expect("RU armour stats");
    assert_eq!(a.armour, Some(1500));
    assert_eq!(a.energy_shield, Some(300));
    assert_eq!(a.armour_q20, Some(1636));
    assert_eq!(a.energy_shield_q20, Some(327));

    let ring = parse_item(RU_RARE_RING).expect("parse RU ring");
    assert_eq!(ring.category, ItemCategory::Ring);
    assert_eq!(ring.base_type, "Кольцо Разлома");
    assert_eq!(ring.quality, Some(20));
    assert_eq!(ring.quality_type.as_deref(), Some("свойства здоровья"));
    assert_eq!(
        ring.mods
            .iter()
            .filter(|m| m.kind == ModKind::Implicit)
            .count(),
        1
    );
    assert_eq!(
        ring.mods
            .iter()
            .filter(|m| m.kind == ModKind::Explicit)
            .count(),
        6
    );

    let ws = parse_item(RU_RARE_WAYSTONE).expect("parse RU waystone");
    assert_eq!(ws.category, ItemCategory::Waystone);
    assert!(ws.corrupted);
    let ws_stats = ws.waystone.as_ref().expect("RU waystone stats");
    assert_eq!(ws_stats.tier, Some(15));
    assert_eq!(ws_stats.revives, Some(0));
    assert_eq!(ws_stats.item_rarity, Some(36));
    assert_eq!(ws_stats.pack_size, Some(30));
    assert_eq!(ws_stats.monster_effectiveness, Some(30));
    assert_eq!(ws_stats.waystone_drop_chance, Some(90));
    assert!(ws.mods.iter().any(|m| m.unscalable));

    let tablet = parse_item(RU_RARE_TABLET).expect("parse RU tablet");
    assert_eq!(tablet.category, ItemCategory::Tablet);
    assert_eq!(tablet.uses_remaining, Some(10));
    assert!(tablet.flags.mirrored);
    assert!(!tablet.flags.is_modifiable());

    let uncut = parse_item(RU_UNCUT_SKILL_GEM).expect("parse RU uncut gem");
    assert_eq!(uncut.category, ItemCategory::UncutSkillGem);
    assert_eq!(uncut.gem_level, Some(19));

    let rune = parse_item(RU_CURRENCY_RUNE).expect("parse RU rune");
    assert_eq!(rune.category, ItemCategory::Rune);
    assert_eq!(rune.stack_size.unwrap().count, 1250);

    let shield = parse_item(RU_NORMAL_SHIELD).expect("parse RU normal shield");
    assert_eq!(shield.category, ItemCategory::Shield);
    assert_eq!(shield.base_type, "Полированный тарч");
    assert!(shield.flags.sanctified);
    assert!(!shield.flags.is_modifiable());
    assert_eq!(shield.armour.as_ref().unwrap().block_chance, Some(25));
    // Sanctified items cannot gain quality, so Q20 stays equal to current value.
    assert_eq!(shield.armour.as_ref().unwrap().armour_q20, Some(71));
    assert!(shield.mods.iter().any(|m| m.kind == ModKind::Skill));
}

#[test]
fn parses_cannot_use_and_unidentified_tier_and_twice_corrupted() {
    let raw = "\
Item Class: Rings
Rarity: Magic
You cannot use this item. Its stats will be ignored
--------
Sapphire Ring
--------
Item Level: 54
--------
{ Implicit Modifier — Elemental, Cold, Resistance }
+23(20-30)% to Cold Resistance
--------
Unidentified (Tier 4)
--------
Twice Corrupted
";
    let item = parse_item(raw).expect("parse edge-case item");
    assert!(item.flags.cannot_use);
    assert!(item.flags.unidentified);
    assert_eq!(item.flags.unidentified_tier, Some(4));
    assert!(item.flags.twice_corrupted);
    assert!(item.corrupted);
    assert_eq!(item.base_type, "Sapphire Ring");
    assert_eq!(item.mods.len(), 1);
}
