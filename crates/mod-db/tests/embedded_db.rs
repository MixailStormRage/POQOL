use std::path::Path;

use core_types::Locale;
use item_parser::parse_item;
use mod_db::{ModDatabase, ModFilter, ModSource, poe2db_url, resolve_pool_slug};

#[test]
fn embedded_database_loads_all_pools_and_queries_real_fixtures() {
    let db = ModDatabase::load_embedded();
    assert!(
        db.pools().len() > 50,
        "expected > 50 item pools, got {}",
        db.pools().len()
    );
    assert!(
        db.mod_count() > 1000,
        "expected > 1000 unique mods, got {}",
        db.mod_count()
    );

    // 1. EN Rare Body Armour (includes 2-line hybrid prefix Hardened)
    let chest_txt = include_str!("../../../tests/fixtures/en_rare_body_armour_advanced.txt");
    let chest = parse_item(chest_txt).expect("chest fixture must parse");
    let chest_res = db
        .query_for_item(
            &chest,
            &ModFilter {
                filter_by_ilvl: true,
                ..Default::default()
            },
            Locale::En,
        )
        .expect("chest pool must resolve");
    assert_eq!(chest_res.pool_slug, "Body_Armours_str");
    assert_eq!(chest_res.slots.prefixes_used, 3);
    assert_eq!(chest_res.slots.prefixes_max, 3);
    assert_eq!(chest_res.slots.prefixes_free(), 0);
    assert_eq!(chest_res.slots.suffixes_used, 3);
    assert_eq!(chest_res.slots.suffixes_max, 3);
    assert!(!chest_res.slots.slots_estimated);
    assert!(
        !chest_res.blocked_groups.is_empty(),
        "expected matched mod groups on chest"
    );
    assert!(!chest_res.prefixes.is_empty());
    assert!(!chest_res.suffixes.is_empty());
    assert!(
        chest_res
            .prefixes
            .iter()
            .filter(|f| f.source == ModSource::Base)
            .all(|f| !f.display_text.is_empty())
    );

    // Verify iLvl <= 80 enforcement
    for fam in chest_res.prefixes.iter().chain(chest_res.suffixes.iter()) {
        for t in &fam.tiers {
            assert!(
                t.ilvl <= 80,
                "tier {} exceeded item ilvl 80 in {}",
                t.ilvl,
                fam.mod_group
            );
        }
    }

    // 2. RU Rare Bow (2 Fractured/Desecrated prefixes, 2 suffixes)
    let bow_txt = include_str!("../../../tests/fixtures/ru_rare_bow_advanced.txt");
    let bow = parse_item(bow_txt).expect("bow fixture must parse");
    assert_eq!(resolve_pool_slug(&bow), Some("Bows"));
    let bow_res = db
        .query_for_item(
            &bow,
            &ModFilter {
                filter_by_ilvl: true,
                ..Default::default()
            },
            Locale::Ru,
        )
        .expect("bow pool must resolve");
    assert_eq!(bow_res.slots.prefixes_used, 2);
    assert_eq!(bow_res.slots.prefixes_free(), 1);
    assert_eq!(bow_res.slots.suffixes_used, 2);
    assert_eq!(bow_res.slots.suffixes_free(), 1);
    assert!(!bow_res.blocked_groups.is_empty());
    assert!(
        bow_res
            .prefixes
            .iter()
            .chain(bow_res.suffixes.iter())
            .any(|f| !f.regex_fragment.is_empty())
    );

    // 3. EN Rare Amulet (Fractured + Desecrated Amanamu)
    let amu_txt = include_str!("../../../tests/fixtures/en_rare_amulet_fractured_desecrated.txt");
    let amu = parse_item(amu_txt).expect("amulet fixture must parse");
    let amu_res = db
        .query_for_item(
            &amu,
            &ModFilter {
                filter_by_ilvl: true,
                ..Default::default()
            },
            Locale::En,
        )
        .expect("amulet pool must resolve");
    assert_eq!(amu_res.pool_slug, "Amulets");
    assert_eq!(amu_res.slots.prefixes_used, 3);
    assert_eq!(amu_res.slots.suffixes_used, 3);
    assert!(amu_res.blocked_groups.len() >= 4);

    // 4. PoE2DB URL & override fallback
    assert_eq!(
        poe2db_url("Bows", Locale::Ru),
        "https://poe2db.tw/ru/Bows#ModifiersCalc"
    );
    assert_eq!(
        poe2db_url("Bows", Locale::En),
        "https://poe2db.tw/us/Bows#ModifiersCalc"
    );
    let fallback = ModDatabase::load_with_override(Some(Path::new("missing_data_bin_zst")));
    assert_eq!(fallback.pools().len(), db.pools().len());
}
