//! Built-in bilingual (RU + EN) Vendor / Stash quick-filter property catalog.

use core_types::Locale;

use crate::ast::{AstNode, and, exclude, literal, or};
use crate::model::{LocalizedList, LocalizedString};

/// Single vendor/stash quick-filter definition (e.g. Movement Speed 30%, Resistances,
/// +Skills, Item Level >= N, or item-base class chips).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VendorProperty {
    pub id: &'static str,
    pub group_ru: &'static str,
    pub group_en: &'static str,
    pub label_ru: &'static str,
    pub label_en: &'static str,
    pub regex_ru: &'static str,
    pub regex_en: &'static str,
    pub has_numeric_input: bool,
    pub numeric_suffix_ru: &'static str,
    pub numeric_suffix_en: &'static str,
    pub regex_exclude_ru: &'static [&'static str],
    pub regex_exclude_en: &'static [&'static str],
}

impl VendorProperty {
    /// Returns localized group header.
    #[must_use]
    pub const fn group(&self, locale: Locale) -> &'static str {
        match locale {
            Locale::Ru => self.group_ru,
            Locale::En => self.group_en,
        }
    }

    /// Returns localized chip label.
    #[must_use]
    pub const fn label(&self, locale: Locale) -> &'static str {
        match locale {
            Locale::Ru => self.label_ru,
            Locale::En => self.label_en,
        }
    }

    /// Returns localized regex fragment.
    #[must_use]
    pub const fn regex(&self, locale: Locale) -> &'static str {
        match locale {
            Locale::Ru => self.regex_ru,
            Locale::En => self.regex_en,
        }
    }

    /// Returns localized numeric suffix for threshold-based vendor properties (`Item Level >= N`).
    #[must_use]
    pub const fn numeric_suffix(&self, locale: Locale) -> &'static str {
        match locale {
            Locale::Ru => self.numeric_suffix_ru,
            Locale::En => self.numeric_suffix_en,
        }
    }

    /// Returns localized cross-family exclusion substrings.
    #[must_use]
    pub const fn excludes(&self, locale: Locale) -> &'static [&'static str] {
        match locale {
            Locale::Ru => self.regex_exclude_ru,
            Locale::En => self.regex_exclude_en,
        }
    }

    /// Builds AST nodes for this property given an optional `min` numeric bound and excludes.
    #[must_use]
    pub fn to_ast_node(
        &self,
        locale: Locale,
        min_val: Option<u32>,
        is_excluded: bool,
    ) -> Option<AstNode> {
        let node = if self.has_numeric_input {
            let min = min_val?;
            let suffix = self.numeric_suffix(locale);
            AstNode::Range {
                min: Some(min),
                max: None,
                suffix: Some(suffix.to_owned()),
                prefix: None,
                exact: Some(true),
                anchor_start: false,
                anchor_end: None,
                reversed: true,
                colon_anchor: true,
                threshold: false,
                sign_prefix: None,
            }
        } else {
            let pat = self.regex(locale);
            if pat.is_empty() {
                return None;
            }
            literal(pat)
        };

        if is_excluded {
            return Some(exclude(node));
        }

        let excl = self.excludes(locale);
        if excl.is_empty() {
            Some(node)
        } else if excl.len() == 1 {
            Some(and(vec![node, exclude(literal(excl[0]))]))
        } else {
            Some(and(vec![
                node,
                exclude(or(excl.iter().map(|&e| literal(e)).collect())),
            ]))
        }
    }
}

/// Converts a [`VendorProperty`] into localized strings for JSON/preset interop if needed.
#[must_use]
pub fn vendor_property_strings(prop: &VendorProperty) -> (LocalizedString, LocalizedList) {
    (
        LocalizedString::new(prop.regex_ru, prop.regex_en),
        LocalizedList {
            ru: prop
                .regex_exclude_ru
                .iter()
                .map(|&s| s.to_owned())
                .collect(),
            en: prop
                .regex_exclude_en
                .iter()
                .map(|&s| s.to_owned())
                .collect(),
        },
    )
}

/// Complete bilingual list of verified PoE 2 Vendor / Stash quick-filter properties.
pub const VENDOR_PROPERTIES: &[VendorProperty] = &[
    // Properties
    VendorProperty {
        id: "atr-quality",
        group_ru: "Свойства предмета",
        group_en: "Item Properties",
        label_ru: "Качество",
        label_en: "Quality",
        regex_ru: "качеств",
        regex_en: "quality:",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "atr-sockets",
        group_ru: "Свойства предмета",
        group_en: "Item Properties",
        label_ru: "Гнёзда",
        label_en: "Sockets",
        regex_ru: "гнёзд",
        regex_en: "sockets:",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    // Speed
    VendorProperty {
        id: "mod-attack-speed",
        group_ru: "Скорость",
        group_en: "Speed",
        label_ru: "Скорость атаки",
        label_en: "Attack Speed",
        regex_ru: "скорость атаки",
        regex_en: "attack speed",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "mod-cast-speed",
        group_ru: "Скорость",
        group_en: "Speed",
        label_ru: "Скорость сотворения",
        label_en: "Cast Speed",
        regex_ru: "сотворени",
        regex_en: "cast speed",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    // Movement speed thresholds (boots)
    VendorProperty {
        id: "30ms",
        group_ru: "Скорость передвижения",
        group_en: "Movement Speed",
        label_ru: "МС 30%",
        label_en: "MS 30%",
        regex_ru: "^30%.*передвижени",
        regex_en: "^30%.*movement speed",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "25ms",
        group_ru: "Скорость передвижения",
        group_en: "Movement Speed",
        label_ru: "МС 25%",
        label_en: "MS 25%",
        regex_ru: "^25%.*передвижени",
        regex_en: "^25%.*movement speed",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "20ms",
        group_ru: "Скорость передвижения",
        group_en: "Movement Speed",
        label_ru: "МС 20%",
        label_en: "MS 20%",
        regex_ru: "^20%.*передвижени",
        regex_en: "^20%.*movement speed",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "15ms",
        group_ru: "Скорость передвижения",
        group_en: "Movement Speed",
        label_ru: "МС 15%",
        label_en: "MS 15%",
        regex_ru: "^15%.*передвижени",
        regex_en: "^15%.*movement speed",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "10ms",
        group_ru: "Скорость передвижения",
        group_en: "Movement Speed",
        label_ru: "МС 10%",
        label_en: "MS 10%",
        regex_ru: "^10%.*передвижени",
        regex_en: "^10%.*movement speed",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    // Resistances
    VendorProperty {
        id: "res-fire",
        group_ru: "Сопротивления",
        group_en: "Resistances",
        label_ru: "Сопр. огню",
        label_en: "Fire Resistance",
        regex_ru: "огню",
        regex_en: "fire resistance",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "res-cold",
        group_ru: "Сопротивления",
        group_en: "Resistances",
        label_ru: "Сопр. холоду",
        label_en: "Cold Resistance",
        regex_ru: "холоду",
        regex_en: "cold resistance",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "res-lightning",
        group_ru: "Сопротивления",
        group_en: "Resistances",
        label_ru: "Сопр. молниям",
        label_en: "Lightning Resistance",
        regex_ru: "молни",
        regex_en: "lightning resistance",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "res-chaos",
        group_ru: "Сопротивления",
        group_en: "Resistances",
        label_ru: "Сопр. хаосу",
        label_en: "Chaos Resistance",
        regex_ru: "хаосу",
        regex_en: "chaos resistance",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    // Core modifiers
    VendorProperty {
        id: "mod-physical",
        group_ru: "Модификаторы",
        group_en: "Modifiers",
        label_ru: "Физ. урон",
        label_en: "Physical Damage",
        regex_ru: "физическ",
        regex_en: "physical damage",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "mod-spellDamage",
        group_ru: "Модификаторы",
        group_en: "Modifiers",
        label_ru: "Урон от чар",
        label_en: "Spell Damage",
        regex_ru: "от чар",
        regex_en: "spell damage",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "mod-elemental",
        group_ru: "Модификаторы",
        group_en: "Modifiers",
        label_ru: "Стихийный урон",
        label_en: "Elemental Damage",
        regex_ru: "стихийн",
        regex_en: "elemental damage",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "mod-spirit",
        group_ru: "Модификаторы",
        group_en: "Modifiers",
        label_ru: "+Дух",
        label_en: "+Spirit",
        regex_ru: "дух",
        regex_en: "to spirit",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "mod-rarity",
        group_ru: "Модификаторы",
        group_en: "Modifiers",
        label_ru: "Редкость предм.",
        label_en: "Item Rarity",
        regex_ru: "редкость",
        regex_en: "rarity of items",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "mod-max-life",
        group_ru: "Модификаторы",
        group_en: "Modifiers",
        label_ru: "Макс. здоровье",
        label_en: "Maximum Life",
        regex_ru: "максимум. здоровья",
        regex_en: "maximum life",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "mod-max-mana",
        group_ru: "Модификаторы",
        group_en: "Modifiers",
        label_ru: "Макс. мана",
        label_en: "Maximum Mana",
        regex_ru: "максимум. маны",
        regex_en: "maximum mana",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    // Skills
    VendorProperty {
        id: "mod-skill",
        group_ru: "Умения",
        group_en: "Skills",
        label_ru: "+Ур. всех камней умений",
        label_en: "+Level of all Skill Gems",
        regex_ru: "к уровню всех камней умений",
        regex_en: "to level of all .*skills",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "mod-skill-minion",
        group_ru: "Умения",
        group_en: "Skills",
        label_ru: "+Ур. умений приспеш.",
        label_en: "+Level of Minion Skills",
        regex_ru: "умений приспешников",
        regex_en: "level of all minion skills",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "mod-skill-spell",
        group_ru: "Умения",
        group_en: "Skills",
        label_ru: "+Ур. умений чар",
        label_en: "+Level of Spell Skills",
        regex_ru: "к уровню.*умений чар",
        regex_en: "level of all spell skills",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "mod-skill-melee",
        group_ru: "Умения",
        group_en: "Skills",
        label_ru: "+Ур. умений ближ. боя",
        label_en: "+Level of Melee Skills",
        regex_ru: "умений ближнего боя",
        regex_en: "level of all melee skills",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "mod-skill-projectile",
        group_ru: "Умения",
        group_en: "Skills",
        label_ru: "+Ур. умений снарядов",
        label_en: "+Level of Projectile Skills",
        regex_ru: "умений снарядов",
        regex_en: "level of all projectile skills",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    // Attributes
    VendorProperty {
        id: "mod-str",
        group_ru: "Характеристики",
        group_en: "Attributes",
        label_ru: "Сила",
        label_en: "Strength",
        regex_ru: "к силе",
        regex_en: "to strength",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "mod-dex",
        group_ru: "Характеристики",
        group_en: "Attributes",
        label_ru: "Ловкость",
        label_en: "Dexterity",
        regex_ru: "к ловкости",
        regex_en: "to dexterity",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "mod-int",
        group_ru: "Характеристики",
        group_en: "Attributes",
        label_ru: "Интеллект",
        label_en: "Intelligence",
        regex_ru: "к интеллекту",
        regex_en: "to intelligence",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    // Levels
    VendorProperty {
        id: "atr-itemlevel",
        group_ru: "Уровень",
        group_en: "Level",
        label_ru: "Ур. предмета ≥N",
        label_en: "Item Level ≥N",
        regex_ru: "",
        regex_en: "",
        has_numeric_input: true,
        numeric_suffix_ru: "уровень предмета",
        numeric_suffix_en: "item level",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "atr-charlevel",
        group_ru: "Уровень",
        group_en: "Level",
        label_ru: "Треб. уровень ≥N",
        label_en: "Req. Level ≥N",
        regex_ru: "",
        regex_en: "",
        has_numeric_input: true,
        numeric_suffix_ru: "требуемый уровень",
        numeric_suffix_en: "requires level",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    // Rarity
    VendorProperty {
        id: "itemtype-rare",
        group_ru: "Редкость предмета",
        group_en: "Rarity",
        label_ru: "Редкий",
        label_en: "Rare",
        regex_ru: "ть: р",
        regex_en: "ty: r",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "itemtype-magic",
        group_ru: "Редкость предмета",
        group_en: "Rarity",
        label_ru: "Волшебный",
        label_en: "Magic",
        regex_ru: "ть: в",
        regex_en: "ty: m",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "itemtype-normal",
        group_ru: "Редкость предмета",
        group_en: "Rarity",
        label_ru: "Обычный",
        label_en: "Normal",
        regex_ru: "ть: о",
        regex_en: "ty: n",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    // Popular base classes (base-name stems)
    VendorProperty {
        id: "type-amulet",
        group_ru: "Класс — Украшения",
        group_en: "Class — Jewellery",
        label_ru: "Амулеты",
        label_en: "Amulets",
        regex_ru: "амулет|цепочка",
        regex_en: "amulet",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "type-rings",
        group_ru: "Класс — Украшения",
        group_en: "Class — Jewellery",
        label_ru: "Кольца",
        label_en: "Rings",
        regex_ru: "кольц|печатка|обруч",
        regex_en: "ring",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "type-belts",
        group_ru: "Класс — Украшения",
        group_en: "Class — Jewellery",
        label_ru: "Пояса",
        label_en: "Belts",
        regex_ru: "пояс|ремень",
        regex_en: "belt|sash",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "type-bows",
        group_ru: "Класс — Оружие",
        group_en: "Class — Weapons",
        label_ru: "Луки",
        label_en: "Bows",
        regex_ru: "лук",
        regex_en: "bow",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &["самострел"],
        regex_exclude_en: &["crossbow"],
    },
    VendorProperty {
        id: "type-crossbow",
        group_ru: "Класс — Оружие",
        group_en: "Class — Weapons",
        label_ru: "Самострелы",
        label_en: "Crossbows",
        regex_ru: "самострел|пушка",
        regex_en: "crossbow",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "type-wands",
        group_ru: "Класс — Оружие",
        group_en: "Class — Weapons",
        label_ru: "Жезлы",
        label_en: "Wands",
        regex_ru: "жезл|вилка",
        regex_en: "wand",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "type-staves",
        group_ru: "Класс — Оружие",
        group_en: "Class — Weapons",
        label_ru: "Посохи",
        label_en: "Staves",
        regex_ru: "посох",
        regex_en: "staff",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &["боевой посох", "боевые посохи"],
        regex_exclude_en: &["quarterstaff"],
    },
    VendorProperty {
        id: "type-q-staves",
        group_ru: "Класс — Оружие",
        group_en: "Class — Weapons",
        label_ru: "Боевые посохи",
        label_en: "Quarterstaves",
        regex_ru: "боевой посох|боевые посохи",
        regex_en: "quarterstaff",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "type-sceptres",
        group_ru: "Класс — Оружие",
        group_en: "Class — Weapons",
        label_ru: "Скипетры",
        label_en: "Sceptres",
        regex_ru: "скипетр",
        regex_en: "sceptre",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
    VendorProperty {
        id: "type-boots",
        group_ru: "Класс — Экипировка",
        group_en: "Class — Armour",
        label_ru: "Сапоги",
        label_en: "Boots",
        regex_ru: "понож|сапог|сандали|тапочк|сабатон|ботинк|ботфорт|калиги",
        regex_en: "greaves|boots|sandals|slippers|sabatons|shoes|leggings",
        has_numeric_input: false,
        numeric_suffix_ru: "",
        numeric_suffix_en: "",
        regex_exclude_ru: &[],
        regex_exclude_en: &[],
    },
];
