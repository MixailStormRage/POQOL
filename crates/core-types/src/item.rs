use serde::{Deserialize, Serialize};

use crate::Locale;

/// Item rarity classification in Path of Exile 2.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ItemRarity {
    Normal,
    Magic,
    Rare,
    Unique,
    Currency,
    Gem,
    DivinationCard,
    Quest,
    #[default]
    Unknown,
}

impl ItemRarity {
    /// Returns a concise display label for UI badges.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Magic => "Magic",
            Self::Rare => "Rare",
            Self::Unique => "Unique",
            Self::Currency => "Currency",
            Self::Gem => "Gem",
            Self::DivinationCard => "Divination Card",
            Self::Quest => "Quest",
            Self::Unknown => "Unknown",
        }
    }
}

/// Normalized Path of Exile 2 item category independent of client language.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ItemCategory {
    // Weapons
    Bow,
    Crossbow,
    OneHandSword,
    TwoHandSword,
    OneHandAxe,
    TwoHandAxe,
    OneHandMace,
    TwoHandMace,
    Quarterstaff,
    Spear,
    Flail,
    Claw,
    Dagger,
    Wand,
    Staff,
    Sceptre,
    Talisman,
    Trap,
    FishingRod,
    // Armour & Offhand
    Helmet,
    BodyArmour,
    Gloves,
    Boots,
    Shield,
    Buckler,
    Focus,
    Quiver,
    // Jewellery
    Amulet,
    Ring,
    Belt,
    // Flasks & Charms
    LifeFlask,
    ManaFlask,
    Charm,
    // Jewels
    Jewel,
    TimelessJewel,
    // Gems
    SkillGem,
    SupportGem,
    MetaGem,
    UncutSkillGem,
    UncutSpiritGem,
    UncutSupportGem,
    // Endgame & Content
    Waystone,
    Tablet,
    Relic,
    MapFragment,
    TrialCoin,
    ExpeditionLogbook,
    // Currency & Socketables
    Currency,
    Rune,
    SoulCore,
    Omen,
    Essence,
    Catalyst,
    DistilledEmotion,
    // Other
    DivinationCard,
    Quest,
    #[default]
    Unknown,
}

impl ItemCategory {
    /// Returns true if this category represents a weapon (martial or caster).
    #[must_use]
    pub const fn is_weapon(self) -> bool {
        matches!(
            self,
            Self::Bow
                | Self::Crossbow
                | Self::OneHandSword
                | Self::TwoHandSword
                | Self::OneHandAxe
                | Self::TwoHandAxe
                | Self::OneHandMace
                | Self::TwoHandMace
                | Self::Quarterstaff
                | Self::Spear
                | Self::Flail
                | Self::Claw
                | Self::Dagger
                | Self::Wand
                | Self::Staff
                | Self::Sceptre
                | Self::Talisman
                | Self::Trap
                | Self::FishingRod
        )
    }

    /// Returns true if this category represents armour or shield/focus/buckler.
    #[must_use]
    pub const fn is_armour(self) -> bool {
        matches!(
            self,
            Self::Helmet
                | Self::BodyArmour
                | Self::Gloves
                | Self::Boots
                | Self::Shield
                | Self::Buckler
                | Self::Focus
        )
    }

    /// Returns true if this category represents any skill, support, meta, or uncut gem.
    #[must_use]
    pub const fn is_gem(self) -> bool {
        matches!(
            self,
            Self::SkillGem
                | Self::SupportGem
                | Self::MetaGem
                | Self::UncutSkillGem
                | Self::UncutSpiritGem
                | Self::UncutSupportGem
        )
    }

    /// Returns the official PoE 2 Trade API category filter id when known.
    #[must_use]
    pub const fn trade_category_id(self) -> Option<&'static str> {
        match self {
            Self::Bow => Some("weapon.bow"),
            Self::Crossbow => Some("weapon.crossbow"),
            Self::OneHandSword => Some("weapon.onesword"),
            Self::TwoHandSword => Some("weapon.twosword"),
            Self::OneHandAxe => Some("weapon.oneaxe"),
            Self::TwoHandAxe => Some("weapon.twoaxe"),
            Self::OneHandMace => Some("weapon.onemace"),
            Self::TwoHandMace => Some("weapon.twomace"),
            Self::Quarterstaff => Some("weapon.warstaff"),
            Self::Spear => Some("weapon.spear"),
            Self::Flail => Some("weapon.flail"),
            Self::Claw => Some("weapon.claw"),
            Self::Dagger => Some("weapon.dagger"),
            Self::Wand => Some("weapon.wand"),
            Self::Staff => Some("weapon.staff"),
            Self::Sceptre => Some("weapon.sceptre"),
            Self::Talisman => Some("weapon.talisman"),
            Self::Helmet => Some("armour.helmet"),
            Self::BodyArmour => Some("armour.chest"),
            Self::Gloves => Some("armour.gloves"),
            Self::Boots => Some("armour.boots"),
            Self::Shield => Some("armour.shield"),
            Self::Buckler => Some("armour.buckler"),
            Self::Focus => Some("armour.focus"),
            Self::Quiver => Some("armour.quiver"),
            Self::Amulet => Some("accessory.amulet"),
            Self::Ring => Some("accessory.ring"),
            Self::Belt => Some("accessory.belt"),
            Self::LifeFlask => Some("flask.life"),
            Self::ManaFlask => Some("flask.mana"),
            Self::Charm => Some("flask.charm"),
            Self::Jewel | Self::TimelessJewel => Some("jewel"),
            Self::SkillGem | Self::MetaGem => Some("gem.activegem"),
            Self::SupportGem => Some("gem.supportgem"),
            Self::UncutSkillGem | Self::UncutSpiritGem | Self::UncutSupportGem => Some("currency"),
            Self::Waystone => Some("map.waystone"),
            Self::Tablet => Some("map.tablet"),
            Self::Relic => Some("sanctum.relic"),
            Self::MapFragment | Self::TrialCoin | Self::ExpeditionLogbook => Some("map.fragment"),
            Self::Currency
            | Self::Rune
            | Self::SoulCore
            | Self::Omen
            | Self::Essence
            | Self::Catalyst
            | Self::DistilledEmotion => Some("currency"),
            Self::DivinationCard => Some("card"),
            Self::Trap | Self::FishingRod | Self::Quest | Self::Unknown => None,
        }
    }

    /// Returns a human-readable category label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Bow => "Bow",
            Self::Crossbow => "Crossbow",
            Self::OneHandSword => "One-Hand Sword",
            Self::TwoHandSword => "Two-Hand Sword",
            Self::OneHandAxe => "One-Hand Axe",
            Self::TwoHandAxe => "Two-Hand Axe",
            Self::OneHandMace => "One-Hand Mace",
            Self::TwoHandMace => "Two-Hand Mace",
            Self::Quarterstaff => "Quarterstaff",
            Self::Spear => "Spear",
            Self::Flail => "Flail",
            Self::Claw => "Claw",
            Self::Dagger => "Dagger",
            Self::Wand => "Wand",
            Self::Staff => "Staff",
            Self::Sceptre => "Sceptre",
            Self::Talisman => "Talisman",
            Self::Trap => "Trap",
            Self::FishingRod => "Fishing Rod",
            Self::Helmet => "Helmet",
            Self::BodyArmour => "Body Armour",
            Self::Gloves => "Gloves",
            Self::Boots => "Boots",
            Self::Shield => "Shield",
            Self::Buckler => "Buckler",
            Self::Focus => "Focus",
            Self::Quiver => "Quiver",
            Self::Amulet => "Amulet",
            Self::Ring => "Ring",
            Self::Belt => "Belt",
            Self::LifeFlask => "Life Flask",
            Self::ManaFlask => "Mana Flask",
            Self::Charm => "Charm",
            Self::Jewel => "Jewel",
            Self::TimelessJewel => "Timeless Jewel",
            Self::SkillGem => "Skill Gem",
            Self::SupportGem => "Support Gem",
            Self::MetaGem => "Meta Gem",
            Self::UncutSkillGem => "Uncut Skill Gem",
            Self::UncutSpiritGem => "Uncut Spirit Gem",
            Self::UncutSupportGem => "Uncut Support Gem",
            Self::Waystone => "Waystone",
            Self::Tablet => "Precursor Tablet",
            Self::Relic => "Relic",
            Self::MapFragment => "Map Fragment",
            Self::TrialCoin => "Trial Coin",
            Self::ExpeditionLogbook => "Expedition Logbook",
            Self::Currency => "Currency",
            Self::Rune => "Rune",
            Self::SoulCore => "Soul Core",
            Self::Omen => "Omen",
            Self::Essence => "Essence",
            Self::Catalyst => "Catalyst",
            Self::DistilledEmotion => "Distilled Emotion",
            Self::DivinationCard => "Divination Card",
            Self::Quest => "Quest",
            Self::Unknown => "Unknown",
        }
    }
}

/// Modifier source/bucket on an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModKind {
    Implicit,
    Explicit,
    Enchant,
    Augment,
    Fractured,
    Desecrated,
    Crafted,
    Skill,
    Sanctum,
    Veiled,
}

impl ModKind {
    /// Short badge label for compact UI rendering.
    #[must_use]
    pub const fn badge(self) -> &'static str {
        match self {
            Self::Implicit => "IMP",
            Self::Explicit => "EXP",
            Self::Enchant => "ENC",
            Self::Augment => "RUNE",
            Self::Fractured => "FRAC",
            Self::Desecrated => "DESC",
            Self::Crafted => "CRAFT",
            Self::Skill => "SKILL",
            Self::Sanctum => "RELIC",
            Self::Veiled => "VEIL",
        }
    }
}

/// Affix slot / generation extracted from `Ctrl+Alt+C` advanced mod descriptions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModGeneration {
    Prefix,
    Suffix,
    Implicit,
    Enchant,
    Corrupted,
    Unique,
    VaalUnique,
}

/// Whether a modifier scales the item locally or applies globally to the character.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModScope {
    Local,
    #[default]
    Global,
}

/// Numeric value extracted from a modifier line, optionally with its roll range from `Ctrl+Alt+C`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StatValue {
    pub value: f64,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl StatValue {
    /// Creates a plain numeric value without explicit roll bounds.
    #[must_use]
    pub const fn plain(value: f64) -> Self {
        Self {
            value,
            min: None,
            max: None,
        }
    }

    /// Creates a numeric value with `[min, max]` roll bounds.
    #[must_use]
    pub const fn with_range(value: f64, min: f64, max: f64) -> Self {
        Self {
            value,
            min: Some(min),
            max: Some(max),
        }
    }
}

/// Single parsed stat modifier line with extracted metadata and numeric values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatMod {
    pub raw_text: String,
    pub template: String,
    pub kind: ModKind,
    pub generation: Option<ModGeneration>,
    pub affix_name: Option<String>,
    pub tier: Option<u32>,
    pub rank: Option<u32>,
    pub tags: Vec<String>,
    pub scope: ModScope,
    pub unscalable: bool,
    pub forgemarked: bool,
    pub values: Vec<StatValue>,
}

/// Minimum level and attribute requirements.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemRequirements {
    pub level: Option<u32>,
    pub str: Option<u32>,
    pub dex: Option<u32>,
    pub int: Option<u32>,
}

/// Min-max weapon damage range.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DamageRange {
    pub min: f64,
    pub max: f64,
}

impl DamageRange {
    /// Returns the arithmetic midpoint `(min + max) / 2.0`.
    #[must_use]
    pub fn average(self) -> f64 {
        (self.min + self.max) * 0.5
    }
}

/// Weapon properties and derived DPS / Q20 DPS metrics.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct WeaponStats {
    pub physical: Option<DamageRange>,
    pub fire: Option<DamageRange>,
    pub cold: Option<DamageRange>,
    pub lightning: Option<DamageRange>,
    pub chaos: Option<DamageRange>,
    pub elemental_avg: Option<f64>,
    pub crit_chance: Option<f64>,
    pub attacks_per_second: Option<f64>,
    pub reload_time: Option<f64>,
    pub spirit: Option<u32>,
    pub pdps: Option<f64>,
    pub edps: Option<f64>,
    pub cdps: Option<f64>,
    pub total_dps: Option<f64>,
    pub pdps_q20: Option<f64>,
    pub total_dps_q20: Option<f64>,
}

/// Armour / shield / focus defences and derived Q20 values.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArmourStats {
    pub armour: Option<u32>,
    pub evasion: Option<u32>,
    pub energy_shield: Option<u32>,
    pub runic_ward: Option<u32>,
    pub block_chance: Option<u32>,
    pub armour_q20: Option<u32>,
    pub evasion_q20: Option<u32>,
    pub energy_shield_q20: Option<u32>,
    pub runic_ward_q20: Option<u32>,
}

/// Waystone (endgame map) header properties in Path of Exile 2.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaystoneStats {
    pub tier: Option<u32>,
    pub revives: Option<u32>,
    pub pack_size: Option<i32>,
    pub magic_monsters: Option<i32>,
    pub rare_monsters: Option<i32>,
    pub waystone_drop_chance: Option<i32>,
    pub item_rarity: Option<i32>,
    pub monster_rarity: Option<i32>,
    pub monster_effectiveness: Option<i32>,
}

/// Socket layout on equipment (augment/rune sockets `S`) or skill gems (`G`).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SocketInfo {
    pub augment_sockets: u32,
    pub gem_sockets: u32,
    pub raw: String,
}

/// Currency / stackable item stack count.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackSize {
    pub count: u32,
    pub max: u32,
}

/// Item state flags (Corrupted, Mirrored, Sanctified, Fractured, Desecrated, Forgemarked, etc.).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemFlags {
    pub unidentified: bool,
    pub unidentified_tier: Option<u32>,
    pub corrupted: bool,
    pub twice_corrupted: bool,
    pub unmodifiable: bool,
    pub mirrored: bool,
    pub sanctified: bool,
    pub fractured: bool,
    pub desecrated: bool,
    pub forgemarked: bool,
    pub foil: bool,
    pub synthesised: bool,
    pub cannot_use: bool,
}

impl ItemFlags {
    /// Returns true if currency/quality can still modify this item (not corrupted/mirrored/sanctified).
    #[must_use]
    pub const fn is_modifiable(&self) -> bool {
        !self.corrupted
            && !self.twice_corrupted
            && !self.unmodifiable
            && !self.mirrored
            && !self.sanctified
    }
}

/// Parsed representation of a Path of Exile 2 item copied from the clipboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub locale: Locale,
    pub rarity: ItemRarity,
    pub category: ItemCategory,
    pub item_class: String,
    pub name: Option<String>,
    pub base_type: String,
    pub item_level: Option<u32>,
    pub quality: Option<u32>,
    pub quality_type: Option<String>,
    pub gem_level: Option<u32>,
    pub area_level: Option<u32>,
    pub uses_remaining: Option<u32>,
    pub number_of_trials: Option<u32>,
    pub charm_slots: Option<u32>,
    pub requirements: Option<ItemRequirements>,
    pub sockets: Option<SocketInfo>,
    pub stack_size: Option<StackSize>,
    pub weapon: Option<WeaponStats>,
    pub armour: Option<ArmourStats>,
    pub waystone: Option<WaystoneStats>,
    pub flags: ItemFlags,
    pub corrupted: bool,
    pub price_note: Option<String>,
    pub has_advanced_mod_desc: bool,
    pub mods: Vec<StatMod>,
    pub raw_text: String,
}

impl Item {
    /// Returns the display title (unique/rare name + base type, or just base type).
    #[must_use]
    pub fn display_name(&self) -> String {
        match &self.name {
            Some(name) if !name.is_empty() && name != &self.base_type => {
                format!("{name} — {}", self.base_type)
            }
            _ => self.base_type.clone(),
        }
    }

    /// Counts explicit prefixes (including fractured/desecrated/crafted prefixes).
    #[must_use]
    pub fn prefix_count(&self) -> usize {
        self.mods
            .iter()
            .filter(|m| m.generation == Some(ModGeneration::Prefix))
            .count()
    }

    /// Counts explicit suffixes (including fractured/desecrated/crafted suffixes).
    #[must_use]
    pub fn suffix_count(&self) -> usize {
        self.mods
            .iter()
            .filter(|m| m.generation == Some(ModGeneration::Suffix))
            .count()
    }
}
