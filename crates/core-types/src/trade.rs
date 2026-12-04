use serde::{Deserialize, Serialize};

/// Single listing returned by the PoE 2 Trade API.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PriceListing {
    pub id: String,
    pub price_amount: f64,
    pub price_currency: String,
    pub seller_account: String,
    pub indexed_at: String,
}
