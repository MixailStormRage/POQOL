//! Waystone item-level condition builders (tier `[min..max]`, rarity grades, Corrupted,
//! and Delirious) for both Russian and English Path of Exile 2 clients.

use std::collections::HashSet;

use core_types::Locale;

use crate::ast::{AstNode, exclude, literal};

/// Current Waystone tier cap in Path of Exile 2 (`T1..=T16`).
pub const WAYSTONE_MAX_TIER: u32 = 16;

/// Item rarity filter option for Waystones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WaystoneRarity {
    Normal,
    Magic,
    Rare,
}

impl WaystoneRarity {
    /// Localized search fragment uniquely matching the `Rarity: <grade>` line without matching mod lines.
    #[must_use]
    pub const fn fragment(self, locale: Locale) -> &'static str {
        match (self, locale) {
            (Self::Normal, Locale::Ru) => "ть: о",
            (Self::Magic, Locale::Ru) => "ть: в",
            (Self::Rare, Locale::Ru) => "ть: р",
            (Self::Normal, Locale::En) => "ty: n",
            (Self::Magic, Locale::En) => "ty: m",
            (Self::Rare, Locale::En) => "ty: r",
        }
    }

    const fn char_code(self, locale: Locale) -> char {
        match (self, locale) {
            (Self::Normal, Locale::Ru) => 'о',
            (Self::Magic, Locale::Ru) => 'в',
            (Self::Rare, Locale::Ru) => 'р',
            (Self::Normal, Locale::En) => 'n',
            (Self::Magic, Locale::En) => 'm',
            (Self::Rare, Locale::En) => 'r',
        }
    }
}

/// Builds 0–2 AST nodes matching Waystone tier `[min_tier, max_tier]` (inclusive).
///
/// Accounts for prefix false positives (e.g. `T1` matching `T10..T16`, or cross-decade `[8-9]`
/// matching `T15..T16` after `.*`) using Path D bridges and item-wide `Exclude` guards.
#[must_use]
pub fn build_waystone_tier_nodes(
    min_tier: Option<u32>,
    max_tier: Option<u32>,
    locale: Locale,
) -> Vec<AstNode> {
    let min = min_tier.unwrap_or(1);
    let max = max_tier.unwrap_or(WAYSTONE_MAX_TIER).min(WAYSTONE_MAX_TIER);
    if min < 1 || max < 1 || min > max || (min <= 1 && max >= WAYSTONE_MAX_TIER) {
        return Vec::new();
    }

    let (literal_pfx, bridge_pfx) = match locale {
        Locale::Ru => (r"Ур\. ", r"Ур\..*"),
        Locale::En => ("tier ", "tier.*"),
    };
    let max_tens = WAYSTONE_MAX_TIER / 10;

    if min == max {
        let mut nodes = vec![literal(format!("{literal_pfx}{min}"))];
        if min <= max_tens {
            nodes.push(exclude(literal(format!("{bridge_pfx}{min}[0-9]"))));
        }
        return nodes;
    }

    if max <= 9 {
        let mut nodes = vec![literal(format!("{literal_pfx}[{min}-{max}]"))];
        if min <= max_tens {
            nodes.push(exclude(literal(format!("{bridge_pfx}1[0-9]"))));
        }
        return nodes;
    }

    if min >= 10 {
        return vec![literal(format!(
            "{literal_pfx}1[{}-{}]",
            min % 10,
            max % 10
        ))];
    }

    let positive = format!("{bridge_pfx}[{min}-9]|{bridge_pfx}1[0-{}]", max % 10);
    vec![
        literal(positive),
        exclude(literal(format!("{bridge_pfx}1[{}-9]", (max % 10) + 1))),
    ]
}

/// Builds an AST node matching any of the selected Waystone rarity grades (`Normal`, `Magic`, `Rare`).
#[must_use]
pub fn build_waystone_rarity_node(
    selected: &HashSet<WaystoneRarity>,
    locale: Locale,
) -> Option<AstNode> {
    let ordered = [
        WaystoneRarity::Normal,
        WaystoneRarity::Magic,
        WaystoneRarity::Rare,
    ];
    let present: Vec<WaystoneRarity> = ordered
        .into_iter()
        .filter(|r| selected.contains(r))
        .collect();

    match present.len() {
        0 => None,
        1 => Some(literal(present[0].fragment(locale))),
        _ => {
            let letters: String = present.iter().map(|r| r.char_code(locale)).collect();
            let prefix = match locale {
                Locale::Ru => "ть: ",
                Locale::En => "ty: ",
            };
            Some(literal(format!("{prefix}[{letters}]")))
        }
    }
}

/// Returns the localized regex fragment for matching corrupted Waystones.
#[must_use]
pub const fn corrupted_fragment(locale: Locale) -> &'static str {
    match locale {
        Locale::Ru => "оскверн",
        Locale::En => "corrupted",
    }
}

/// Returns the localized regex fragment for matching Delirium-instilled Waystones.
#[must_use]
pub const fn delirious_fragment(locale: Locale) -> &'static str {
    match locale {
        Locale::Ru => "делириум",
        Locale::En => "delirious",
    }
}
