use rust_decimal::Decimal;
use rust_decimal_macros::dec;

use crate::types::order::{Order, Side};

/// One unit (1.0)
pub const ONE: Decimal = dec!(1);

/// Basis points divisor
pub const BPS_DIVISOR: Decimal = dec!(10000);

/// Check if two orders are crossing (can match)
///
/// Rules:
/// - BUY vs SELL: buy_price >= sell_price
/// - BUY vs BUY (MINT): price_a + price_b >= 1.0
/// - SELL vs SELL (MERGE): price_a + price_b <= 1.0
pub fn is_crossing(order_a: &Order, order_b: &Order) -> bool {
    match (order_a.side, order_b.side) {
        (Side::Buy, Side::Buy) => {
            // MINT: both are bids, must add up to >= 1
            order_a.price + order_b.price >= ONE
        }
        (Side::Sell, Side::Sell) => {
            // MERGE: both are asks, must add up to <= 1
            order_a.price + order_b.price <= ONE
        }
        (Side::Buy, Side::Sell) => {
            // COMPLEMENTARY: bid >= ask
            order_a.price >= order_b.price
        }
        (Side::Sell, Side::Buy) => {
            // COMPLEMENTARY: bid >= ask
            order_b.price >= order_a.price
        }
    }
}

/// Calculate symmetric fee (Polymarket formula)
/// fee = rate * min(price, 1-price) * tokens
pub fn calculate_fee(fee_rate_bps: u32, price: Decimal, tokens: Decimal) -> Decimal {
    if fee_rate_bps == 0 || price.is_zero() || price >= ONE {
        return Decimal::ZERO;
    }

    let rate = Decimal::from(fee_rate_bps) / BPS_DIVISOR;
    let min_price = price.min(ONE - price);

    rate * min_price * tokens
}

/// Get execution price for a match
/// For maker-taker, use maker's price (price improvement for taker)
pub fn execution_price(maker: &Order, _taker: &Order) -> Decimal {
    maker.price
}

/// Calculate matched size (min of remaining amounts)
pub fn matched_size(order_a: &Order, order_b: &Order) -> Decimal {
    order_a.remaining.min(order_b.remaining)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::order::{OrderId, TokenId};

    fn make_order(side: Side, price: Decimal, size: Decimal) -> Order {
        Order::new(
            OrderId(1),
            "test".to_string(),
            TokenId(1),
            side,
            price,
            size,
            0,
            0,
        )
    }

    #[test]
    fn test_crossing_buy_vs_sell() {
        let buy = make_order(Side::Buy, dec!(0.60), dec!(100));
        let sell = make_order(Side::Sell, dec!(0.55), dec!(100));
        assert!(is_crossing(&buy, &sell));

        let buy2 = make_order(Side::Buy, dec!(0.50), dec!(100));
        let sell2 = make_order(Side::Sell, dec!(0.55), dec!(100));
        assert!(!is_crossing(&buy2, &sell2));
    }

    #[test]
    fn test_crossing_mint() {
        let yes_buy = make_order(Side::Buy, dec!(0.60), dec!(100));
        let no_buy = make_order(Side::Buy, dec!(0.50), dec!(100));
        assert!(is_crossing(&yes_buy, &no_buy)); // 0.60 + 0.50 >= 1.0

        let yes_buy2 = make_order(Side::Buy, dec!(0.40), dec!(100));
        let no_buy2 = make_order(Side::Buy, dec!(0.50), dec!(100));
        assert!(!is_crossing(&yes_buy2, &no_buy2)); // 0.40 + 0.50 < 1.0
    }

    #[test]
    fn test_crossing_merge() {
        let yes_sell = make_order(Side::Sell, dec!(0.40), dec!(100));
        let no_sell = make_order(Side::Sell, dec!(0.50), dec!(100));
        assert!(is_crossing(&yes_sell, &no_sell)); // 0.40 + 0.50 <= 1.0

        let yes_sell2 = make_order(Side::Sell, dec!(0.60), dec!(100));
        let no_sell2 = make_order(Side::Sell, dec!(0.50), dec!(100));
        assert!(!is_crossing(&yes_sell2, &no_sell2)); // 0.60 + 0.50 > 1.0
    }

    #[test]
    fn test_fee_calculation() {
        // At price 0.5: fee = 100bps * 0.5 * 100 = 0.5
        let fee = calculate_fee(100, dec!(0.5), dec!(100));
        assert_eq!(fee, dec!(0.5));

        // At price 0.2: fee = 100bps * 0.2 * 100 = 0.2
        let fee2 = calculate_fee(100, dec!(0.2), dec!(100));
        assert_eq!(fee2, dec!(0.2));

        // At price 0.8: fee = 100bps * 0.2 * 100 = 0.2 (symmetric)
        let fee3 = calculate_fee(100, dec!(0.8), dec!(100));
        assert_eq!(fee3, dec!(0.2));
    }
}
