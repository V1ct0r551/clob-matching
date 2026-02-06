use rust_decimal::Decimal;

use super::order::{OrderId, Side, TokenId};

/// Match type determines how orders are settled
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchType {
    /// BUY vs SELL: Direct exchange
    Complementary,
    /// BUY vs BUY (YES + NO): Mint new tokens
    Mint,
    /// SELL vs SELL (YES + NO): Merge tokens to collateral
    Merge,
    /// Cross-question conversion (NegRisk):
    /// BUY YES_i matches with SELL NO_j (for all j != i)
    /// Example: BUY YES_C + SELL NO_A + SELL NO_B → Convert
    Convert,
}

/// A single fill
#[derive(Debug, Clone)]
pub struct Fill {
    pub order_id: OrderId,
    pub fill_amount: Decimal,
    pub fill_price: Decimal,
    pub fee: Decimal,
}

/// Trade record
#[derive(Debug, Clone)]
pub struct Trade {
    pub id: u64,
    pub taker_order_id: OrderId,
    pub maker_order_id: OrderId,
    pub token_id: TokenId,
    pub match_type: MatchType,
    pub price: Decimal,
    pub size: Decimal,
    pub taker_side: Side,
    pub taker_fee: Decimal,
    pub maker_fee: Decimal,
    pub timestamp: u64,
}
