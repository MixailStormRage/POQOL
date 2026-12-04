use serde::{Deserialize, Serialize};

use crate::Locale;

/// Item rarity classification in Path of Exile 2.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ItemRarity {
    Normal,
    Magic,
    Rare,
    Unique,
    Currency,
    Gem,
    Unknown,
}

/// Modifier category on an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ModKind {
    Implicit,
    Explicit,
    Enchant,
    Rune,
    Crafted,
}

/// Single parsed stat modifier line with extracted numeric values.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StatMod {
    pub raw_text: String,
    pub kind: ModKind,
    pub values: Vec<f64>,
}

/// Parsed representation of a Path of Exile 2 item copied from the clipboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub locale: Locale,
    pub rarity: ItemRarity,
    pub item_class: String,
    pub name: Option<String>,
    pub base_type: String,
    pub item_level: Option<u32>,
    pub quality: Option<u32>,
    pub corrupted: bool,
    pub mods: Vec<StatMod>,
}
