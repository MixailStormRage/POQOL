//! Official Path of Exile 2 client strings for EN and RU localizations.

use core_types::{ItemRarity, Locale};

/// Localized clipboard labels and keywords for a specific PoE 2 game client language.
#[derive(Debug, Clone, Copy)]
pub struct ClientStrings {
    pub locale: Locale,
    pub item_class: &'static str,
    pub rarity: &'static str,
    pub rarity_normal: &'static str,
    pub rarity_magic: &'static str,
    pub rarity_rare: &'static str,
    pub rarity_unique: &'static str,
    pub rarity_gem: &'static str,
    pub rarity_currency: &'static str,
    pub rarity_divcard: &'static str,
    pub rarity_quest: &'static str,
    pub cannot_use_item: &'static str,
    pub item_level: &'static str,
    pub corpse_level: &'static str,
    pub area_level: &'static str,
    pub gem_level: &'static str,
    pub stack_size: &'static str,
    pub sockets: &'static str,
    pub quality: &'static str,
    pub requires: &'static str,
    pub level_word: &'static str,
    pub str_words: &'static [&'static str],
    pub dex_words: &'static [&'static str],
    pub int_words: &'static [&'static str],
    pub physical_damage: &'static str,
    pub elemental_damage: &'static str,
    pub fire_damage: &'static str,
    pub cold_damage: &'static str,
    pub lightning_damage: &'static str,
    pub chaos_damage: &'static str,
    pub crit_chance: &'static str,
    pub attack_speed: &'static str,
    pub reload_time: &'static str,
    pub spirit: &'static str,
    pub armour: &'static str,
    pub evasion: &'static str,
    pub energy_shield: &'static str,
    pub runic_ward: &'static str,
    pub block_chance: &'static str,
    pub charm_slots: &'static str,
    pub grants_skill: &'static str,
    pub price_note: &'static str,
    pub number_of_trials: &'static str,
    pub waystone_tier: &'static str,
    pub waystone_revives: &'static str,
    pub waystone_pack_size: &'static str,
    pub waystone_magic_monsters: &'static str,
    pub waystone_rare_monsters: &'static str,
    pub waystone_drop_chance: &'static str,
    pub waystone_item_rarity: &'static str,
    pub waystone_monster_rarity: &'static str,
    pub waystone_effectiveness: &'static str,
    pub corrupted: &'static str,
    pub double_corrupted: &'static str,
    pub unmodifiable: &'static str,
    pub mirrored: &'static str,
    pub sanctified: &'static str,
    pub fractured_item: &'static str,
    pub forgemarked_item: &'static str,
    pub foil_unique: &'static str,
    pub synthesised_item: &'static str,
    pub unidentified_prefix: &'static str,
    pub unidentified_tier_word: &'static str,
    pub prefix_modifier: &'static str,
    pub suffix_modifier: &'static str,
    pub implicit_modifier: &'static str,
    pub enchant_modifier: &'static str,
    pub corrupted_modifier: &'static str,
    pub unique_modifier: &'static str,
    pub vaal_unique_modifier: &'static str,
    pub fractured_modifier: &'static str,
    pub desecrated_modifier: &'static str,
    pub crafted_modifier: &'static str,
    pub master_crafted_modifier: &'static str,
    pub forgemarked_modifier: &'static str,
    pub veiled_prefix: &'static str,
    pub veiled_suffix: &'static str,
    pub unscalable_value: &'static str,
    pub tier_label: &'static str,
    pub rank_label: &'static str,
    pub flask_charges_prefix: &'static str,
    pub timeless_radius: &'static str,
}

pub const EN: ClientStrings = ClientStrings {
    locale: Locale::En,
    item_class: "Item Class: ",
    rarity: "Rarity: ",
    rarity_normal: "Normal",
    rarity_magic: "Magic",
    rarity_rare: "Rare",
    rarity_unique: "Unique",
    rarity_gem: "Gem",
    rarity_currency: "Currency",
    rarity_divcard: "Divination Card",
    rarity_quest: "Quest",
    cannot_use_item: "You cannot use this item. Its stats will be ignored",
    item_level: "Item Level: ",
    corpse_level: "Corpse Level: ",
    area_level: "Area Level: ",
    gem_level: "Level: ",
    stack_size: "Stack Size: ",
    sockets: "Sockets: ",
    quality: "Quality: ",
    requires: "Requires: ",
    level_word: "Level",
    str_words: &["Strength", "Str"],
    dex_words: &["Dexterity", "Dex"],
    int_words: &["Intelligence", "Int"],
    physical_damage: "Physical Damage: ",
    elemental_damage: "Elemental Damage: ",
    fire_damage: "Fire Damage: ",
    cold_damage: "Cold Damage: ",
    lightning_damage: "Lightning Damage: ",
    chaos_damage: "Chaos Damage: ",
    crit_chance: "Critical Hit Chance: ",
    attack_speed: "Attacks per Second: ",
    reload_time: "Reload Time: ",
    spirit: "Spirit: ",
    armour: "Armour: ",
    evasion: "Evasion Rating: ",
    energy_shield: "Energy Shield: ",
    runic_ward: "Runic Ward: ",
    block_chance: "Block chance: ",
    charm_slots: "Charm Slots: ",
    grants_skill: "Grants Skill: ",
    price_note: "Note: ",
    number_of_trials: "Number of Trials: ",
    waystone_tier: "Waystone Tier: ",
    waystone_revives: "Revives Available: ",
    waystone_pack_size: "Pack Size: ",
    waystone_magic_monsters: "Magic Monsters: ",
    waystone_rare_monsters: "Rare Monsters: ",
    waystone_drop_chance: "Waystone Drop Chance: ",
    waystone_item_rarity: "Item Rarity: ",
    waystone_monster_rarity: "Monster Rarity: ",
    waystone_effectiveness: "Monster Effectiveness: ",
    corrupted: "Corrupted",
    double_corrupted: "Twice Corrupted",
    unmodifiable: "Unmodifiable",
    mirrored: "Mirrored",
    sanctified: "Sanctified",
    fractured_item: "Fractured Item",
    forgemarked_item: "Forgemarked",
    foil_unique: "Foil Unique",
    synthesised_item: "Synthesised Item",
    unidentified_prefix: "Unidentified",
    unidentified_tier_word: "Tier",
    prefix_modifier: "Prefix Modifier",
    suffix_modifier: "Suffix Modifier",
    implicit_modifier: "Implicit Modifier",
    enchant_modifier: "Enhancement",
    corrupted_modifier: "Corruption Enhancement",
    unique_modifier: "Unique Modifier",
    vaal_unique_modifier: "Vaal Unique Modifier",
    fractured_modifier: "Fractured",
    desecrated_modifier: "Desecrated",
    crafted_modifier: "Crafted",
    master_crafted_modifier: "Master Crafted",
    forgemarked_modifier: "Forgemarked",
    veiled_prefix: "Desecrated Prefix",
    veiled_suffix: "Desecrated Suffix",
    unscalable_value: " — Unscalable Value",
    tier_label: "Tier: ",
    rank_label: "Rank: ",
    flask_charges_prefix: "Currently has ",
    timeless_radius: "Radius: ",
};

pub const RU: ClientStrings = ClientStrings {
    locale: Locale::Ru,
    item_class: "Класс предмета: ",
    rarity: "Редкость: ",
    rarity_normal: "Обычный",
    rarity_magic: "Волшебный",
    rarity_rare: "Редкий",
    rarity_unique: "Уникальный",
    rarity_gem: "Камень",
    rarity_currency: "Валюта",
    rarity_divcard: "Гадальная карта",
    rarity_quest: "Задание",
    cannot_use_item: "Вы не можете использовать этот предмет, его параметры не будут учтены",
    item_level: "Уровень предмета: ",
    corpse_level: "Труп Уровень: ",
    area_level: "Уровень области: ",
    gem_level: "Уровень: ",
    stack_size: "Размер стопки: ",
    sockets: "Гнезда: ",
    quality: "Качество: ",
    requires: "Требуется: ",
    level_word: "Уровень",
    str_words: &["Сила", "Сил"],
    dex_words: &["Ловкость", "Ловк"],
    int_words: &["Интеллект", "Инт"],
    physical_damage: "Физический урон: ",
    elemental_damage: "Урон от стихий: ",
    fire_damage: "Урон от огня: ",
    cold_damage: "Урон от холода: ",
    lightning_damage: "Урон от молнии: ",
    chaos_damage: "Урон хаосом: ",
    crit_chance: "Шанс крит. попадания: ",
    attack_speed: "Атак в секунду: ",
    reload_time: "Время перезарядки: ",
    spirit: "Дух: ",
    armour: "Броня: ",
    evasion: "Уклонение: ",
    energy_shield: "Энергетический щит: ",
    runic_ward: "Рунический барьер: ",
    block_chance: "Шанс блока: ",
    charm_slots: "Ячейки оберегов: ",
    grants_skill: "Дарует умение: ",
    price_note: "Примечание: ",
    number_of_trials: "Число испытаний: ",
    waystone_tier: "Уровень путевого камня: ",
    waystone_revives: "Доступно возрождений: ",
    waystone_pack_size: "Размер групп монстров: ",
    waystone_magic_monsters: "Волшебные монстры: ",
    waystone_rare_monsters: "Редкие монстры: ",
    waystone_drop_chance: "Шанс выпадения путевого камня: ",
    waystone_item_rarity: "Редкость предметов: ",
    waystone_monster_rarity: "Редкость монстров: ",
    waystone_effectiveness: "Эффективность монстров: ",
    corrupted: "Осквернено",
    double_corrupted: "Дважды осквернено",
    unmodifiable: "Неизменяемый",
    mirrored: "Отражено",
    sanctified: "Освящено",
    fractured_item: "Расколотый предмет",
    forgemarked_item: "Отмечено кузней",
    foil_unique: "Особый уникальный предмет",
    synthesised_item: "Синтезированный предмет",
    unidentified_prefix: "Неопознано",
    unidentified_tier_word: "Ранг",
    prefix_modifier: "Префикс",
    suffix_modifier: "Суффикс",
    implicit_modifier: "Собственное свойство",
    enchant_modifier: "Улучшение",
    corrupted_modifier: "Улучшение от осквернения",
    unique_modifier: "Уникальное свойство",
    vaal_unique_modifier: "Уникальное свойство ваал",
    fractured_modifier: "Расколотое",
    desecrated_modifier: "Очернённое",
    crafted_modifier: "Ремесленное",
    master_crafted_modifier: "Ремесленное",
    forgemarked_modifier: "Отмеченное кузней",
    veiled_prefix: "Очернённый префикс",
    veiled_suffix: "Очернённый суффикс",
    unscalable_value: " — Неизменяемое значение",
    tier_label: "Уровень: ",
    rank_label: "Ранг: ",
    flask_charges_prefix: "Содержит зарядов: ",
    timeless_radius: "Радиус: ",
};

impl ClientStrings {
    /// Parses a localized rarity value into [`ItemRarity`].
    #[must_use]
    pub fn parse_rarity(&self, value: &str) -> ItemRarity {
        let trimmed = value.trim();
        if trimmed == self.rarity_normal {
            ItemRarity::Normal
        } else if trimmed == self.rarity_magic {
            ItemRarity::Magic
        } else if trimmed == self.rarity_rare {
            ItemRarity::Rare
        } else if trimmed == self.rarity_unique {
            ItemRarity::Unique
        } else if trimmed == self.rarity_gem {
            ItemRarity::Gem
        } else if trimmed == self.rarity_currency {
            ItemRarity::Currency
        } else if trimmed == self.rarity_divcard {
            ItemRarity::DivinationCard
        } else if trimmed == self.rarity_quest {
            ItemRarity::Quest
        } else {
            ItemRarity::Unknown
        }
    }

    /// Strips `Superior` / `Exceptional` / `высокого качества` / `Образцовый` prefixes/suffixes
    /// from normal or unidentified item names to recover the clean base type.
    #[must_use]
    pub fn strip_quality_prefix<'a>(&self, name: &'a str) -> &'a str {
        let trimmed = name.trim();
        match self.locale {
            Locale::En => trimmed
                .strip_prefix("Superior ")
                .or_else(|| trimmed.strip_prefix("Exceptional "))
                .or_else(|| trimmed.strip_prefix("Synthesised "))
                .unwrap_or(trimmed),
            Locale::Ru => {
                let s = trimmed
                    .strip_suffix(" высокого качества")
                    .unwrap_or(trimmed);
                for prefix in [
                    "Образцовый ",
                    "Образцовая ",
                    "Образцовое ",
                    "Образцовые ",
                    "Синтезированный ",
                    "Синтезированная ",
                    "Синтезированное ",
                    "Синтезированные ",
                ] {
                    if let Some(rest) = s.strip_prefix(prefix) {
                        return rest;
                    }
                }
                s
            }
        }
    }
}

/// Detects client language (`EN` or `RU`) from the first section lines.
#[must_use]
pub fn detect_strings(header_lines: &[&str]) -> Option<&'static ClientStrings> {
    for line in header_lines {
        if line.starts_with(EN.item_class) || line.starts_with(EN.rarity) {
            return Some(&EN);
        }
        if line.starts_with(RU.item_class) || line.starts_with(RU.rarity) {
            return Some(&RU);
        }
    }
    None
}
