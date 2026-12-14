use std::collections::{HashMap, HashSet};

use core_types::{CharHealthLevel, Locale};
use regex_gen::ast::{
    MixedOrOptions, MultiRangeSlot, SignPrefix, and, exclude, literal, literal_with_id, mixed_or,
    multi_range, or, range,
};
use regex_gen::atlas::build_atlas_regex;
use regex_gen::builder::{
    BuildSelectionOptions, TokenRangeOverride, build_ast_from_selections,
    build_mixed_ast_from_selections, truncate_mixed_or_literals,
};
use regex_gen::catalog::{RegexCatalog, RegexCategoryId};
use regex_gen::compiler::{CompileOptions, compile};
use regex_gen::limits::{
    MAX_SEARCH_LENGTH, get_char_count, get_char_health, split_over_limit_regex, validate_length,
};
use regex_gen::matcher::{
    GameItemText, has_unsupported_optional, match_poe2_regex_item, match_quoted_group,
    parse_quoted_groups,
};
use regex_gen::model::{
    AffixType, GameToken, LocalizedList, LocalizedString, OptimizationEntry, SearchLogic,
};
use regex_gen::number_regex::{
    generate_enumerated_range_regex, generate_max_number_regex, generate_number_regex,
};
use regex_gen::optimizer::{
    collect_collapsed_token_ids, optimize, remove_conflicting_excludes, truncate_suffix,
};
use regex_gen::path_d::{has_path_d_group, path_d_transform};
use regex_gen::vendor::VENDOR_PROPERTIES;
use regex_gen::waystone::{WaystoneRarity, build_waystone_rarity_node, build_waystone_tier_nodes};
use regex_gen::yofication::{apply_runtime_yofication, apply_yofication};

fn opts_ru(round10: bool) -> CompileOptions {
    CompileOptions {
        locale: Locale::Ru,
        round10,
    }
}

fn mk_token(id: &str, affix: AffixType, raw_ru: &str, tpl_ru: &str, regex_ru: &str) -> GameToken {
    GameToken {
        id: id.to_owned(),
        category: "test".to_owned(),
        affix,
        raw_text: LocalizedString::new(raw_ru, ""),
        raw_text_template: LocalizedString::new(tpl_ru, ""),
        regex: LocalizedString::new(regex_ru, ""),
        family_key: LocalizedString::new(tpl_ru, ""),
        ..Default::default()
    }
}

#[test]
fn compiler_handles_literals_or_and_excludes_inside_quotes() {
    assert_eq!(compile(&literal("цепя"), opts_ru(true)), "\"цепя\"");
    assert_eq!(
        compile(&or(vec![literal("огн"), literal("хол")]), opts_ru(true)),
        "\"огн|хол\""
    );
    assert_eq!(
        compile(&and(vec![literal("corr"), literal("m q")]), opts_ru(true)),
        "\"corr\" \"m q\""
    );
    assert_eq!(
        compile(&exclude(literal("проклят")), opts_ru(true)),
        "\"!проклят\""
    );
    assert_eq!(
        compile(
            &exclude(or(vec![literal("проклят"), literal("сопротивлен")])),
            opts_ru(true)
        ),
        "\"!проклят|сопротивлен\""
    );

    let full = compile(
        &and(vec![
            or(vec![literal("огн"), literal("хол")]),
            exclude(literal("проклят")),
            range(Some(40), None, Some("путев".to_owned())),
        ]),
        opts_ru(true),
    );
    assert_eq!(full, r#""огн|хол" "!проклят" "([4-9][0-9]|\d{3,}).*путев""#);
    assert!(!full.contains("!\""));
}

#[test]
fn compiler_handles_ranges_enumeration_prefixes_and_multi_range() {
    assert_eq!(
        compile(
            &range(Some(40), Some(80), Some("m q".to_owned())),
            opts_ru(true)
        ),
        "\"(4[0-9]|5[0-9]|6[0-9]|7[0-9]|80).*m q\""
    );
    assert_eq!(
        compile(&range(Some(3), Some(7), None), opts_ru(false)),
        "\"[3-7]\""
    );
    assert_eq!(
        compile(
            &range(None, Some(50), Some("m q".to_owned())),
            opts_ru(true)
        ),
        "\"([0-9]|[1-4][0-9]|50).*m q\""
    );
    assert_eq!(
        compile(
            &range(Some(100), Some(200), Some("жизн".to_owned())),
            opts_ru(false)
        ),
        r#""\d{3,}.*жизн" "([0-9]|[1-9][0-9]|[1-1][0-9][0-9]|200).*жизн""#
    );

    let prefixed = compile(
        &regex_gen::ast::AstNode::Range {
            min: Some(60),
            max: None,
            suffix: Some("больше опыта".to_owned()),
            prefix: Some("даруют на".to_owned()),
            exact: None,
            anchor_start: false,
            anchor_end: None,
            reversed: false,
            colon_anchor: false,
            threshold: false,
            sign_prefix: None,
        },
        opts_ru(false),
    );
    assert_eq!(prefixed, r#""даруют на ([6-9][0-9]|\d{3,}).*больше опыта""#);

    let multi = compile(
        &multi_range(
            vec![
                MultiRangeSlot {
                    min: Some(10),
                    max: Some(15),
                    prefix: "От".to_owned(),
                },
                MultiRangeSlot {
                    min: Some(25),
                    max: Some(30),
                    prefix: "до".to_owned(),
                },
            ],
            "урона",
            Some(true),
            false,
        ),
        opts_ru(true),
    );
    assert_eq!(multi, "\"От 1[0-5].*до (2[5-9]|30).*урона\"");
}

#[test]
fn compiler_mixed_or_and_in_or_transforms_and_anchor_first_alt_only() {
    let basic = compile(
        &and(vec![
            exclude(literal("BAD")),
            literal("MUST"),
            mixed_or(
                vec![literal("OPT1"), literal("OPT2")],
                MixedOrOptions {
                    anchor_first_alt_only: true,
                },
            ),
        ]),
        opts_ru(true),
    );
    assert_eq!(basic, "\"!BAD\" \"MUST\" \"OPT1|OPT2\"");

    let anchored = compile(
        &mixed_or(
            vec![literal("^A"), literal("^B"), literal("^C")],
            MixedOrOptions {
                anchor_first_alt_only: true,
            },
        ),
        opts_ru(true),
    );
    assert_eq!(anchored, "\"^A|B|C\"");

    // iter 108 merge + iter 49 negative lookahead inside OR
    let and_in_or = compile(
        &or(vec![
            and(vec![literal("имеют"), literal("скорость атаки")]),
            and(vec![
                literal("увеличение урона"),
                exclude(literal("Приспеш")),
            ]),
        ]),
        opts_ru(true),
    );
    assert_eq!(
        and_in_or,
        "\"имеют.*скорость атаки|^(?!.*Приспеш).*увеличение урона\""
    );

    // Reversed RANGE inside MIXED_OR uses Path D distribution
    let mixed_rev = compile(
        &and(vec![
            literal("MUST"),
            mixed_or(
                vec![regex_gen::ast::AstNode::Range {
                    min: Some(6),
                    max: Some(16),
                    suffix: Some("пробивает".to_owned()),
                    prefix: None,
                    exact: None,
                    anchor_start: false,
                    anchor_end: Some("%".to_owned()),
                    reversed: true,
                    colon_anchor: false,
                    threshold: false,
                    sign_prefix: None,
                }],
                MixedOrOptions {
                    anchor_first_alt_only: true,
                },
            ),
        ]),
        opts_ru(true),
    );
    assert_eq!(
        mixed_rev,
        "\"MUST\" \"пробивает.*[6-9]%|пробивает.*1[0-6]%\""
    );
}

#[test]
fn optimizer_executes_all_four_phases_faithfully() {
    let mut table = HashMap::new();
    table.insert(
        "waystone.enfeeble:waystone.temporal:waystone.ele".to_owned(),
        OptimizationEntry {
            ids: vec![
                "waystone.enfeeble".to_owned(),
                "waystone.temporal".to_owned(),
                "waystone.ele".to_owned(),
            ],
            regex: LocalizedString::new("проклят", ""),
            weight: 7.0,
            count: 3,
            ..Default::default()
        },
    );

    // Phase 1 deduplication
    let dedup = optimize(
        &or(vec![
            literal_with_id("к сопротивлению огню", "belt.fire1"),
            literal_with_id("к сопротивлению огню", "belt.fire2"),
        ]),
        &table,
        Locale::Ru,
    );
    assert!(matches!(
        dedup,
        regex_gen::ast::AstNode::Literal {
            ref value,
            token_id: Some(ref tid)
        } if value == "к сопротивлению огню" && tid.starts_with("dedup:")
    ));

    // Phase 2 opt table replacement + collapsed IDs collection
    let opted = optimize(
        &or(vec![
            literal_with_id("обесц", "waystone.enfeeble"),
            literal_with_id("цепя", "waystone.temporal"),
            literal_with_id("слаб", "waystone.ele"),
        ]),
        &table,
        Locale::Ru,
    );
    assert_eq!(compile(&opted, opts_ru(true)), "\"проклят\"");
    assert_eq!(collect_collapsed_token_ids(&opted, &table).len(), 3);

    // Strict subset with top-level | Path D MUST NOT apply
    let mut path_d_table = HashMap::new();
    path_d_table.insert(
        "a:b:c".to_owned(),
        OptimizationEntry {
            ids: vec!["a".to_owned(), "b".to_owned(), "c".to_owned()],
            regex: LocalizedString::new("огн.*a|огн.*b|огн.*c", ""),
            weight: 10.0,
            count: 3,
            ..Default::default()
        },
    );
    let subset = optimize(
        &or(vec![
            literal_with_id("Alpha", "a"),
            literal_with_id("Beta", "b"),
        ]),
        &path_d_table,
        Locale::Ru,
    );
    assert_eq!(compile(&subset, opts_ru(true)), "\"Alpha|Beta\"");

    // Phase 3 end-of-suffix truncation + blacklist guard
    assert_eq!(truncate_suffix("эффективность монстров"), "эффективн");
    assert_eq!(truncate_suffix("урон монстров"), "урон монстр");
    assert_eq!(truncate_suffix("монстров на карте"), "монстров на карте");
    assert_eq!(truncate_suffix("редкость предметов"), "редкость предметов");

    // Phase 4 surgical removal of conflicting exclude
    let surgical = remove_conflicting_excludes(&or(vec![
        and(vec![
            literal("X"),
            exclude(or(vec![literal("A"), literal("B"), literal("C")])),
        ]),
        literal("YA"),
    ]));
    assert_eq!(
        compile(&surgical, opts_ru(true)),
        "\"^(?!.*B)(?!.*C).*X|YA\""
    );
    let clean_or = remove_conflicting_excludes(&or(vec![
        and(vec![
            literal("X"),
            exclude(or(vec![literal("A"), literal("B")])),
        ]),
        literal("YA"),
    ]));
    assert_eq!(compile(&clean_or, opts_ru(true)), "\"^(?!.*B).*X|YA\"");
}

#[test]
fn number_regex_generators_and_path_d_match_specification() {
    assert_eq!(generate_number_regex("1", false), r"([1-9]|\d{2,})");
    assert_eq!(generate_number_regex("55", true), r"([5-9][0-9]|\d{3,})");
    assert_eq!(generate_number_regex("100", false), r"\d{3,}");
    assert_eq!(
        generate_number_regex("150", false),
        r"(1[5-9][0-9]|[2-9][0-9][0-9]|\d{4,})"
    );
    assert_eq!(generate_number_regex("5", true), "[0-9]");
    assert_eq!(generate_number_regex("0", false), "");

    assert_eq!(generate_max_number_regex("5", false), "([0-5])");
    assert_eq!(
        generate_max_number_regex("50", false),
        "([0-9]|[1-4][0-9]|50)"
    );
    assert_eq!(
        generate_enumerated_range_regex(27, 30).as_deref(),
        Some("(2[7-9]|30)")
    );
    assert_eq!(
        generate_enumerated_range_regex(98, 102).as_deref(),
        Some("(9[8-9]|10[0-2])")
    );
    assert!(generate_enumerated_range_regex(1, 51).is_none());

    assert!(has_path_d_group("prefix(A|B)"));
    assert!(!has_path_d_group("[её] pack(s)"));
    assert_eq!(
        path_d_transform("prefix(A|B)suffix"),
        "prefix.*A.*suffix|prefix.*B.*suffix"
    );
    assert_eq!(path_d_transform("карт(ь|)"), "карт.*ь|карт");
}

#[test]
fn in_game_matcher_verifies_iter125_phase9b_phase9c_and_blocks() {
    // iter 125 reversed implicit with Path D distribution
    let rarity_node = regex_gen::ast::AstNode::Range {
        min: Some(25),
        max: None,
        suffix: Some("едкость".to_owned()),
        prefix: None,
        exact: None,
        anchor_start: false,
        anchor_end: Some("%".to_owned()),
        reversed: true,
        colon_anchor: false,
        threshold: false,
        sign_prefix: Some(SignPrefix::Plus),
    };
    let eff_node = regex_gen::ast::AstNode::Range {
        min: Some(25),
        max: None,
        suffix: Some("ивность".to_owned()),
        prefix: None,
        exact: None,
        anchor_start: false,
        anchor_end: Some("%".to_owned()),
        reversed: true,
        colon_anchor: false,
        threshold: false,
        sign_prefix: Some(SignPrefix::Plus),
    };
    let regex = compile(&and(vec![rarity_node, eff_node]), opts_ru(true));
    assert!(!regex.contains("едкость.*\\+("));
    assert!(validate_length(&regex).is_ok());

    let item_low = GameItemText {
        implicits: &["Редкость предметов: +15%", "Эффективность монстров: +11%"],
        ..Default::default()
    };
    assert!(!match_poe2_regex_item(&regex, &item_low));

    let item_ok = GameItemText {
        implicits: &["Редкость предметов: +25%", "Эффективность монстров: +30%"],
        ..Default::default()
    };
    assert!(match_poe2_regex_item(&regex, &item_ok));

    let item_range_fp = GameItemText {
        implicits: &[
            "Редкость предметов: +(15-25)%",
            "Эффективность монстров: +30%",
        ],
        ..Default::default()
    };
    assert!(!match_poe2_regex_item(&regex, &item_range_fp));

    // Phase 9b ^ anchor blocks range-notation FP
    let anchored = compile(
        &regex_gen::ast::AstNode::Range {
            min: Some(27),
            max: Some(30),
            suffix: Some("откладывания наград".to_owned()),
            prefix: None,
            exact: None,
            anchor_start: true,
            anchor_end: None,
            reversed: false,
            colon_anchor: false,
            threshold: false,
            sign_prefix: None,
        },
        opts_ru(false),
    );
    assert_eq!(anchored, "\"^(2[7-9]|30).*откладывания наград\"");
    assert!(match_poe2_regex_item(
        &anchored,
        &GameItemText {
            mods: &["27% уменьшение дани откладывания наград"],
            ..Default::default()
        }
    ));
    assert!(!match_poe2_regex_item(
        &anchored,
        &GameItemText {
            mods: &["26(27-50)% уменьшение дани откладывания наград"],
            ..Default::default()
        }
    ));

    // Block isolation: .* must NOT cross mod boundaries
    assert!(!match_poe2_regex_item(
        "\"здоровья.*к силе\"",
        &GameItemText {
            mods: &["+66 к максимуму здоровья", "+23 к силе"],
            ..Default::default()
        }
    ));
    assert!(match_poe2_regex_item(
        "\"здоровья\" \"к силе\"",
        &GameItemText {
            mods: &["+66 к максимуму здоровья", "+23 к силе"],
            ..Default::default()
        }
    ));

    // Lookahead & unsupported optional detection
    assert!(!has_unsupported_optional(
        "^(?!.*Приспеш).*увеличение урона"
    ));
    assert!(has_unsupported_optional("[0-9]?"));
    assert!(match_quoted_group(
        "^(?!.*Приспеш).*увеличение урона",
        "12% увеличение урона"
    ));
    assert!(!match_quoted_group(
        "^(?!.*Приспеш).*увеличение урона",
        "Приспешники имеют 12% увеличение урона"
    ));
}

#[test]
fn limits_yofication_waystone_atlas_vendor_and_builder_work_in_ru_and_en() {
    // Unicode char limit counting on Cyrillic (250 chars max, not UTF-8 bytes)
    let cyr = "а".repeat(MAX_SEARCH_LENGTH);
    assert_eq!(get_char_count(&cyr), MAX_SEARCH_LENGTH);
    assert!(cyr.len() > MAX_SEARCH_LENGTH);
    assert!(validate_length(&cyr).is_ok());
    assert_eq!(get_char_health(&cyr).level, CharHealthLevel::Red);

    let split = split_over_limit_regex(&format!("\"{}\"", vec!["длинныймод"; 30].join("|")));
    assert!(split.len() >= 2);
    assert!(
        split
            .iter()
            .all(|p| get_char_count(p) + 2 <= MAX_SEARCH_LENGTH)
    );

    // Yofication respects 250-char budget
    let yo = apply_yofication("осквернено", &[7], |extra| extra <= 3);
    assert_eq!(yo, "оскверн[её]но");
    let tok = GameToken {
        id: "t1".to_owned(),
        regex: LocalizedString::new("осквернено", ""),
        has_yofication: true,
        yofication_positions: vec![7],
        ..Default::default()
    };
    assert_eq!(
        apply_runtime_yofication("\"осквернено\"", &[tok], Locale::Ru),
        "\"оскверн[её]но\""
    );

    // Waystone RU + EN conditions
    let ws_en = compile(
        &and(build_waystone_tier_nodes(Some(15), Some(16), Locale::En)),
        CompileOptions {
            locale: Locale::En,
            round10: true,
        },
    );
    assert_eq!(ws_en, "\"tier 1[5-6]\"");
    assert!(match_poe2_regex_item(
        &ws_en,
        &GameItemText {
            type_name: Some("Waystone (Tier 16)"),
            rarity: Some("Rarity: Rare"),
            ..Default::default()
        }
    ));

    let rar_set: HashSet<WaystoneRarity> = [WaystoneRarity::Magic, WaystoneRarity::Rare]
        .into_iter()
        .collect();
    let rar_ru = compile(
        &build_waystone_rarity_node(&rar_set, Locale::Ru).unwrap(),
        opts_ru(true),
    );
    assert_eq!(rar_ru, "\"ть: [вр]\"");

    // Atlas jewel OR splitting
    let atlas = build_atlas_regex(&["Служитель Тьмы", "Хранитель духа", "Служитель Тьмы"]);
    assert!(!atlas.is_overflow);
    assert_eq!(atlas.regex, "\"Служитель Тьмы|Хранитель духа\"");

    // Vendor bilingual check
    assert!(
        VENDOR_PROPERTIES
            .iter()
            .any(|p| p.id == "30ms" && !p.regex(Locale::En).is_empty())
    );

    // Selection + Mixed builder + truncation
    let mut t_life = mk_token(
        "belt.life",
        AffixType::Prefix,
        "+80 к максимуму здоровья",
        "+## к максимуму здоровья",
        "максимуму здоровья",
    );
    t_life.ranges = vec![vec![70.0, 99.0]];
    let t_fire = mk_token(
        "belt.fire",
        AffixType::Suffix,
        "+40% к сопротивлению огню",
        "+##% к сопротивлению огню",
        "сопротивлению огню",
    );
    let t_bad = mk_token(
        "belt.bad",
        AffixType::Suffix,
        "Приспешники",
        "Приспешники",
        "Приспеш",
    );

    let mut excl = HashSet::new();
    excl.insert("belt.bad".to_owned());
    let mut ranges = HashMap::new();
    ranges.insert(
        "belt.life".to_owned(),
        TokenRangeOverride {
            min: Some(80),
            max: None,
            filter_slot_index: 0,
            slot_overrides: HashMap::new(),
        },
    );

    let built = build_ast_from_selections(
        &[t_life.clone(), t_bad.clone()],
        &BuildSelectionOptions {
            excluded_ids: &excl,
            global_min: None,
            global_max: None,
            round10: true,
            locale: Locale::Ru,
            per_token_ranges: &ranges,
            search_logic: SearchLogic::And,
            threshold_enabled: false,
        },
    )
    .unwrap();
    let compiled = compile(&built, opts_ru(true));
    assert!(
        parse_quoted_groups(&compiled)
            .iter()
            .any(|g| g == "!Приспеш")
    );
    assert!(compiled.contains(r"\+([8-9][0-9]|\d{3,}).*максимуму здоровья"));

    let mixed = build_mixed_ast_from_selections(
        &[t_life],
        &[t_fire],
        &[t_bad],
        &excl,
        None,
        None,
        Locale::Ru,
        &HashMap::new(),
        false,
    )
    .unwrap();
    let truncated = truncate_mixed_or_literals(&mixed, 8);
    assert_eq!(
        compile(&truncated, opts_ru(true)),
        "\"!Приспеш\" \"максимуму здоровья\" \"сопротив\""
    );
    let _ = LocalizedList::default();
}

#[test]
fn embedded_catalog_loads_all_categories_and_compiles_cleanly() {
    let cat = RegexCatalog::load_embedded();

    for id in [
        RegexCategoryId::Waystone,
        RegexCategoryId::Tablet,
        RegexCategoryId::Relic,
        RegexCategoryId::Jewel,
        RegexCategoryId::Belt,
        RegexCategoryId::Ring,
        RegexCategoryId::Amulet,
    ] {
        let data = cat
            .category_data(id)
            .unwrap_or_else(|| panic!("missing embedded category {id:?}"));
        assert!(
            !data.tokens.is_empty(),
            "category {id:?} should have non-empty tokens"
        );
    }

    assert!(!cat.atlas.jewels.is_empty());
    let mut node_names_ru = Vec::new();
    let mut node_names_en = Vec::new();
    for jewel in &cat.atlas.jewels {
        assert!(!jewel.name.ru.is_empty());
        assert!(!jewel.name.en.is_empty());
        for node in &jewel.nodes {
            assert!(
                !node.name.ru.is_empty(),
                "missing RU node name: {}",
                node.id
            );
            assert!(
                !node.name.en.is_empty(),
                "missing EN node name: {}",
                node.id
            );
            if node_names_ru.len() < 2 {
                node_names_ru.push(node.name.ru.as_str());
                node_names_en.push(node.name.en.as_str());
            }
        }
    }

    let atlas_ru = build_atlas_regex(&node_names_ru);
    let atlas_en = build_atlas_regex(&node_names_en);
    assert!(!atlas_ru.regex.is_empty() && !has_unsupported_optional(&atlas_ru.regex));
    assert!(!atlas_en.regex.is_empty() && !has_unsupported_optional(&atlas_en.regex));

    // Compile sample real tokens across Waystone, Tablet, and Jewel
    for (id, locale) in [
        (RegexCategoryId::Waystone, Locale::Ru),
        (RegexCategoryId::Tablet, Locale::En),
        (RegexCategoryId::Jewel, Locale::En),
    ] {
        let data = cat.category_data(id).unwrap();
        let picks: Vec<GameToken> = data
            .tokens
            .iter()
            .filter(|t| !t.regex.get(locale).is_empty())
            .take(3)
            .cloned()
            .collect();
        assert!(!picks.is_empty(), "no usable tokens for {id:?}");

        let ast = build_ast_from_selections(
            &picks,
            &BuildSelectionOptions {
                excluded_ids: &HashSet::new(),
                global_min: None,
                global_max: None,
                round10: true,
                locale,
                per_token_ranges: &HashMap::new(),
                search_logic: SearchLogic::And,
                threshold_enabled: false,
            },
        )
        .expect("AST must build from real tokens");
        let opt = optimize(&ast, &data.optimization_table, locale);
        let compiled = compile(
            &opt,
            CompileOptions {
                locale,
                round10: true,
            },
        );
        assert!(!compiled.is_empty());
        assert!(
            !has_unsupported_optional(&compiled),
            "unsupported `?` in {id:?} compiled regex: {compiled}"
        );
    }

    // Verify Vendor EN + RU compile cleanly
    for prop in VENDOR_PROPERTIES.iter().take(4) {
        let pat_ru = compile(
            &prop.to_ast_node(Locale::Ru, None, false).unwrap(),
            opts_ru(true),
        );
        let pat_en = compile(
            &prop.to_ast_node(Locale::En, None, false).unwrap(),
            CompileOptions {
                locale: Locale::En,
                round10: true,
            },
        );
        assert!(!has_unsupported_optional(&pat_ru));
        assert!(!has_unsupported_optional(&pat_en));
    }

    // Fallback check for missing override directory
    let fallback = RegexCatalog::load_with_override(Some(std::path::Path::new(
        "nonexistent_override_dir_poqol",
    )));
    assert!(fallback.category_data(RegexCategoryId::Waystone).is_some());
}
