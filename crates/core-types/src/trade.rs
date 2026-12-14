use serde::{Deserialize, Serialize};

use crate::ModKind;

/// Price-check query preset profile controlling how filters and modifiers are preselected.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SearchProfile {
    #[default]
    QuickPrice,
    Exact,
    Broad,
    CraftingBase,
}

impl SearchProfile {
    /// Returns a human-readable profile name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::QuickPrice => "Quick Price",
            Self::Exact => "Exact",
            Self::Broad => "Broad",
            Self::CraftingBase => "Crafting Base",
        }
    }

    /// Converts a zero-based UI index into a [`SearchProfile`].
    #[must_use]
    pub const fn from_index(index: i32) -> Self {
        match index {
            1 => Self::Exact,
            2 => Self::Broad,
            3 => Self::CraftingBase,
            _ => Self::QuickPrice,
        }
    }

    /// Converts this [`SearchProfile`] into a zero-based UI index.
    #[must_use]
    pub const fn to_index(self) -> i32 {
        match self {
            Self::QuickPrice => 0,
            Self::Exact => 1,
            Self::Broad => 2,
            Self::CraftingBase => 3,
        }
    }
}

/// Buyout price currency equivalent filter mapped to PoE 2 Trade2 `trade_filters.filters.price.option`.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PriceCurrencyFilter {
    #[default]
    ExaltedEquivalent,
    ExaltedOrDivine,
    Exalted,
    Divine,
    Chaos,
    Annul,
    Mirror,
}

impl PriceCurrencyFilter {
    /// Returns the PoE 2 Trade2 API `price.option` value, or `None` for default Exalted Orb Equivalent sorting.
    #[must_use]
    pub const fn as_trade_option(self) -> Option<&'static str> {
        match self {
            Self::ExaltedEquivalent => None,
            Self::ExaltedOrDivine => Some("exalted_divine"),
            Self::Exalted => Some("exalted"),
            Self::Divine => Some("divine"),
            Self::Chaos => Some("chaos"),
            Self::Annul => Some("annul"),
            Self::Mirror => Some("mirror"),
        }
    }

    /// Returns a human-readable currency equivalent label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::ExaltedEquivalent => "Exalted Orb Equivalent",
            Self::ExaltedOrDivine => "Exalted or Divine Orbs",
            Self::Exalted => "Exalted Orb",
            Self::Divine => "Divine Orb",
            Self::Chaos => "Chaos Orb",
            Self::Annul => "Orb of Annulment",
            Self::Mirror => "Mirror of Kalandra",
        }
    }

    /// Converts a zero-based UI index into a [`PriceCurrencyFilter`].
    #[must_use]
    pub const fn from_index(index: i32) -> Self {
        match index {
            1 => Self::ExaltedOrDivine,
            2 => Self::Exalted,
            3 => Self::Divine,
            4 => Self::Chaos,
            5 => Self::Annul,
            6 => Self::Mirror,
            _ => Self::ExaltedEquivalent,
        }
    }

    /// Converts this [`PriceCurrencyFilter`] into a zero-based UI index.
    #[must_use]
    pub const fn to_index(self) -> i32 {
        match self {
            Self::ExaltedEquivalent => 0,
            Self::ExaltedOrDivine => 1,
            Self::Exalted => 2,
            Self::Divine => 3,
            Self::Chaos => 4,
            Self::Annul => 5,
            Self::Mirror => 6,
        }
    }
}

/// Seller / trade listing availability state.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ListingStatus {
    #[default]
    Online,
    Afk,
    Offline,
    InstantBuyout,
}

/// Displayable property line extracted from a Trade2 fetched item payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedItemProperty {
    pub name: String,
    pub value: String,
    pub augmented: bool,
}

/// Full item tooltip metadata returned inside `/api/trade2/fetch` responses.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListedItemDetails {
    pub name: String,
    pub type_line: String,
    pub base_type: String,
    pub frame_type: u8,
    pub identified: bool,
    pub corrupted: bool,
    pub fractured: bool,
    pub desecrated: bool,
    pub sockets_count: u32,
    pub properties: Vec<ListedItemProperty>,
    pub requirements: Vec<String>,
    pub enchant_mods: Vec<String>,
    pub rune_mods: Vec<String>,
    pub implicit_mods: Vec<String>,
    pub fractured_mods: Vec<String>,
    pub explicit_mods: Vec<String>,
    pub desecrated_mods: Vec<String>,
    pub crafted_mods: Vec<String>,
    pub dps: Option<f64>,
    pub pdps: Option<f64>,
    pub edps: Option<f64>,
    pub armour: Option<u32>,
    pub evasion: Option<u32>,
    pub energy_shield: Option<u32>,
    pub note: Option<String>,
}

/// Single listing returned by the PoE 2 Trade API.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceListing {
    pub id: String,
    pub price_amount: f64,
    pub price_currency: String,
    pub normalized_divine: Option<f64>,
    pub normalized_exalted: Option<f64>,
    pub seller_account: String,
    pub seller_ign: String,
    pub status: ListingStatus,
    pub indexed_at: String,
    pub relative_time: String,
    pub item_level: Option<u32>,
    pub quality: Option<u32>,
    pub corrupted: bool,
    pub stack_size: Option<u32>,
    pub listed_count: u32,
    #[serde(default)]
    pub details: Option<ListedItemDetails>,
}

/// Instant economy valuation loaded from `poe.ninja/poe2`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NinjaPrice {
    pub name: String,
    pub category: String,
    pub divine_value: f64,
    pub exalted_value: f64,
    pub chaos_value: Option<f64>,
    pub primary_currency: String,
    pub has_market_data: bool,
}

impl NinjaPrice {
    /// Formats the instant `poe.ninja` price in Divine Orbs (>= 0.5 div) or Exalted Orbs.
    #[must_use]
    pub fn formatted_price(&self) -> String {
        if !self.has_market_data {
            return "No market data".to_owned();
        }
        if self.divine_value >= 0.5 {
            if self.exalted_value >= 0.1 {
                format!(
                    "{:.2} div (~{:.1} ex)",
                    self.divine_value, self.exalted_value
                )
            } else {
                format!("{:.2} div", self.divine_value)
            }
        } else if self.exalted_value >= 0.05 {
            format!("{:.1} ex", self.exalted_value)
        } else if let Some(chaos) = self.chaos_value
            && chaos > 0.0
        {
            format!("{chaos:.1} chaos")
        } else {
            format!("{:.2} ex", self.exalted_value)
        }
    }
}

/// Single parsed modifier mapped (if known) to a Trade2 API stat filter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolvedStatFilter {
    pub mod_index: usize,
    pub stat_id: Option<String>,
    pub option_id: Option<u32>,
    pub text: String,
    pub kind: ModKind,
    pub tier: Option<u32>,
    pub enabled: bool,
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub rolled_value: Option<f64>,
    pub roll_min: Option<f64>,
    pub roll_max: Option<f64>,
    pub is_local: bool,
    pub badge: String,
}

/// Item-level, defence, DPS, and status filters constructed for a Trade2 API query.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct ItemQueryFilters {
    pub profile: SearchProfile,
    pub league: String,
    pub use_base_type: bool,
    pub rarity_filter: Option<String>,
    pub ilvl_min: Option<u32>,
    pub ilvl_enabled: bool,
    pub quality_min: Option<u32>,
    pub quality_enabled: bool,
    pub sockets_min: Option<u32>,
    pub sockets_enabled: bool,
    pub dps_min: Option<f64>,
    pub dps_enabled: bool,
    pub pdps_min: Option<f64>,
    pub pdps_enabled: bool,
    pub armour_min: Option<u32>,
    pub armour_enabled: bool,
    pub evasion_min: Option<u32>,
    pub evasion_enabled: bool,
    pub es_min: Option<u32>,
    pub es_enabled: bool,
    pub waystone_tier: Option<u32>,
    pub waystone_tier_enabled: bool,
    pub gem_level_min: Option<u32>,
    pub gem_level_enabled: bool,
    pub corrupted: Option<bool>,
    pub corrupted_enabled: bool,
    pub fractured: Option<bool>,
    pub fractured_enabled: bool,
    pub online_only: bool,
    #[serde(default)]
    pub price_currency: PriceCurrencyFilter,
}

/// Complete response from executing a Trade2 `search` + `fetch` pipeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TradeSearchOutcome {
    pub query_id: String,
    pub total: u64,
    pub listings: Vec<PriceListing>,
    pub trade_url: String,
    pub median_summary: Option<String>,
    #[serde(default)]
    pub all_result_ids: Vec<String>,
    #[serde(default)]
    pub fetched_count: usize,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_profile_roundtrips_indices() {
        for idx in 0..=3 {
            let profile = SearchProfile::from_index(idx);
            assert_eq!(profile.to_index(), idx);
        }
        assert_eq!(SearchProfile::from_index(99), SearchProfile::QuickPrice);
    }

    #[test]
    fn price_currency_filter_roundtrips_indices_and_trade_options() {
        let expected_options = [
            (0, None),
            (1, Some("exalted_divine")),
            (2, Some("exalted")),
            (3, Some("divine")),
            (4, Some("chaos")),
            (5, Some("annul")),
            (6, Some("mirror")),
        ];
        for (idx, opt) in expected_options {
            let filter = PriceCurrencyFilter::from_index(idx);
            assert_eq!(filter.to_index(), idx);
            assert_eq!(filter.as_trade_option(), opt);
        }
        assert_eq!(
            PriceCurrencyFilter::from_index(99),
            PriceCurrencyFilter::ExaltedEquivalent
        );
    }

    #[test]
    fn ninja_price_formats_divine_and_exalted() {
        let div = NinjaPrice {
            name: "Headhunter".to_owned(),
            category: "Unique".to_owned(),
            divine_value: 12.5,
            exalted_value: 250.0,
            chaos_value: Some(600.0),
            primary_currency: "divine".to_owned(),
            has_market_data: true,
        };
        assert_eq!(div.formatted_price(), "12.50 div (~250.0 ex)");

        let ex = NinjaPrice {
            name: "Lesser Iron Rune".to_owned(),
            category: "Runes".to_owned(),
            divine_value: 0.05,
            exalted_value: 3.2,
            chaos_value: None,
            primary_currency: "divine".to_owned(),
            has_market_data: true,
        };
        assert_eq!(ex.formatted_price(), "3.2 ex");

        let no_data = NinjaPrice {
            name: "Unknown".to_owned(),
            category: "Currency".to_owned(),
            divine_value: 0.0,
            exalted_value: 0.0,
            chaos_value: None,
            primary_currency: "divine".to_owned(),
            has_market_data: false,
        };
        assert_eq!(no_data.formatted_price(), "No market data");
    }
}
