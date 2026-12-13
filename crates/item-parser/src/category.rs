//! Normalization of EN and RU `Item Class` headers and base types into [`ItemCategory`].

use core_types::{ItemCategory, ItemRarity};

/// Classifies a PoE 2 item into [`ItemCategory`] using `item_class`, `rarity`, and `base_type`.
#[must_use]
pub fn classify_item(item_class: &str, rarity: ItemRarity, base_type: &str) -> ItemCategory {
    let cls = item_class.trim().to_lowercase();
    let base = base_type.trim().to_lowercase();

    // 1. Direct Item Class mapping (EN + RU)
    if let Some(cat) = map_item_class(&cls) {
        // Refine generic Currency / Socketable / Jewel classes by base name.
        return match cat {
            ItemCategory::Currency => refine_currency_category(&base),
            ItemCategory::Jewel => {
                if base.contains("timeless")
                    || base.contains("heroic tragedy")
                    || base.contains("undying hate")
                    || base.contains("вневременн")
                {
                    ItemCategory::TimelessJewel
                } else {
                    ItemCategory::Jewel
                }
            }
            ItemCategory::MapFragment => {
                if base.contains("djinn barya")
                    || base.contains("inscribed ultimatum")
                    || base.contains("барья джинна")
                    || base.contains("начертанный ультиматум")
                {
                    ItemCategory::TrialCoin
                } else if base.contains("logbook") || base.contains("журнал экспедиции")
                {
                    ItemCategory::ExpeditionLogbook
                } else {
                    ItemCategory::MapFragment
                }
            }
            other => other,
        };
    }

    // 2. Fallback by rarity and base type (e.g., Meta Skill Gems that omit `Item Class:`)
    if rarity == ItemRarity::Gem {
        if base.contains("support") || base.contains("поддержки") {
            return ItemCategory::SupportGem;
        }
        return ItemCategory::SkillGem;
    }

    if rarity == ItemRarity::Currency {
        return refine_currency_category(&base);
    }

    if rarity == ItemRarity::DivinationCard {
        return ItemCategory::DivinationCard;
    }

    if rarity == ItemRarity::Quest {
        return ItemCategory::Quest;
    }

    // Fallback heuristics on base type if item_class was missing or unrecognized.
    if base.starts_with("waystone") || base.starts_with("путевой камень") {
        return ItemCategory::Waystone;
    }
    if base.contains("tablet") || base.contains("плитка") {
        return ItemCategory::Tablet;
    }
    if base.contains("relic") || base.contains("реликвия") {
        return ItemCategory::Relic;
    }

    ItemCategory::Unknown
}

fn map_item_class(cls: &str) -> Option<ItemCategory> {
    match cls {
        // Weapons
        "bows" | "луки" => Some(ItemCategory::Bow),
        "crossbows" | "арбалеты" => Some(ItemCategory::Crossbow),
        "one hand swords" | "одноручные мечи" => Some(ItemCategory::OneHandSword),
        "two hand swords" | "двуручные мечи" => Some(ItemCategory::TwoHandSword),
        "one hand axes" | "одноручные топоры" => Some(ItemCategory::OneHandAxe),
        "two hand axes" | "двуручные топоры" => Some(ItemCategory::TwoHandAxe),
        "one hand maces" | "одноручные булавы" => Some(ItemCategory::OneHandMace),
        "two hand maces" | "двуручные булавы" => Some(ItemCategory::TwoHandMace),
        "quarterstaves" | "warstaves" | "боевые посохи" => {
            Some(ItemCategory::Quarterstaff)
        }
        "spears" | "копья" => Some(ItemCategory::Spear),
        "flails" | "цепы" => Some(ItemCategory::Flail),
        "claws" | "когти" => Some(ItemCategory::Claw),
        "daggers" | "кинжалы" => Some(ItemCategory::Dagger),
        "wands" | "жезлы" => Some(ItemCategory::Wand),
        "staves" | "посохи" => Some(ItemCategory::Staff),
        "sceptres" | "скипетры" => Some(ItemCategory::Sceptre),
        "talismans" | "талисманы" => Some(ItemCategory::Talisman),
        "traps" | "ловушки" => Some(ItemCategory::Trap),
        "fishing rods" | "удочки" => Some(ItemCategory::FishingRod),

        // Armour & Offhand
        "helmets" | "шлемы" => Some(ItemCategory::Helmet),
        "body armours" | "доспехи" | "нательные доспехи" => {
            Some(ItemCategory::BodyArmour)
        }
        "gloves" | "перчатки" => Some(ItemCategory::Gloves),
        "boots" | "обувь" | "сапоги" => Some(ItemCategory::Boots),
        "shields" | "tower shields" | "targes" | "crest shields" | "щиты" => {
            Some(ItemCategory::Shield)
        }
        "bucklers" | "баклеры" => Some(ItemCategory::Buckler),
        "foci" | "focus" | "фокусы" => Some(ItemCategory::Focus),
        "quivers" | "колчаны" => Some(ItemCategory::Quiver),

        // Jewellery
        "amulets" | "амулеты" => Some(ItemCategory::Amulet),
        "rings" | "кольца" => Some(ItemCategory::Ring),
        "belts" | "пояса" => Some(ItemCategory::Belt),

        // Flasks & Charms
        "life flasks" | "флаконы жизни" => Some(ItemCategory::LifeFlask),
        "mana flasks" | "флаконы маны" => Some(ItemCategory::ManaFlask),
        "charms" | "обереги" => Some(ItemCategory::Charm),

        // Jewels
        "jewels" | "самоцветы" => Some(ItemCategory::Jewel),

        // Gems
        "skill gems" | "камни умений" => Some(ItemCategory::SkillGem),
        "support gems" | "камни поддержки" => Some(ItemCategory::SupportGem),
        "meta gems" | "мета-камни" | "метакамни" => Some(ItemCategory::MetaGem),
        "uncut skill gems" | "неогранённые камни умений" | "неограненные камни умений" => {
            Some(ItemCategory::UncutSkillGem)
        }
        "uncut spirit gems" | "неогранённые камни духа" | "неограненные камни духа" => {
            Some(ItemCategory::UncutSpiritGem)
        }
        "uncut support gems" | "неогранённые камни поддержки" | "неограненные камни поддержки" => {
            Some(ItemCategory::UncutSupportGem)
        }

        // Endgame / Maps / Sanctum
        "waystones" | "путевые камни" => Some(ItemCategory::Waystone),
        "tablet" | "tablets" | "precursor tablets" | "плитка" | "плитки" | "плитки предтеч" => {
            Some(ItemCategory::Tablet)
        }
        "relics" | "sanctum relics" | "реликвии" => Some(ItemCategory::Relic),
        "map fragments" | "фрагменты карт" | "pinnacle keys" | "ключи вершин" => {
            Some(ItemCategory::MapFragment)
        }
        "trial coins" | "монеты испытаний" | "inscribed ultimatum" => {
            Some(ItemCategory::TrialCoin)
        }
        "expedition logbooks" | "журналы экспедиции" => {
            Some(ItemCategory::ExpeditionLogbook)
        }

        // Currency & Socketables
        "stackable currency" | "currency" | "валюта" | "складываемая валюта" => {
            Some(ItemCategory::Currency)
        }
        "socketable" | "socketables" | "вставки" | "руны" => Some(ItemCategory::Rune),
        "omen" | "omens" | "предзнаменования" => Some(ItemCategory::Omen),
        "divination cards" | "гадальные карты" => Some(ItemCategory::DivinationCard),
        "quest items" | "предметы заданий" => Some(ItemCategory::Quest),
        _ => None,
    }
}

fn refine_currency_category(base: &str) -> ItemCategory {
    if base.contains("soul core") || base.contains("ядро души") {
        ItemCategory::SoulCore
    } else if base.contains("rune") || base.contains("руна") || base.contains("руны") {
        ItemCategory::Rune
    } else if base.contains("omen of") || base.contains("предзнаменование") {
        ItemCategory::Omen
    } else if base.contains("essence of") || base.contains("сущность") {
        ItemCategory::Essence
    } else if base.contains("catalyst") || base.contains("катализатор") {
        ItemCategory::Catalyst
    } else if base.contains("distilled ")
        || base.contains("liquid ")
        || base.contains("эмоция")
        || base.contains("дистиллирован")
    {
        ItemCategory::DistilledEmotion
    } else if base.starts_with("uncut skill gem")
        || base.starts_with("неогранённый камень умений")
        || base.starts_with("неограненный камень умений")
    {
        ItemCategory::UncutSkillGem
    } else if base.starts_with("uncut spirit gem")
        || base.starts_with("неогранённый камень духа")
        || base.starts_with("неограненный камень духа")
    {
        ItemCategory::UncutSpiritGem
    } else if base.starts_with("uncut support gem")
        || base.starts_with("неогранённый камень поддержки")
        || base.starts_with("неограненный камень поддержки")
    {
        ItemCategory::UncutSupportGem
    } else {
        ItemCategory::Currency
    }
}
