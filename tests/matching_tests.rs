use clob_rs::{Exchange, MatchType, Side};
use rust_decimal_macros::dec;

#[test]
fn test_complementary_match() {
    let mut exchange = Exchange::new();
    exchange.create_market("TEST", 1, 2);

    // Alice sells 100 YES at $0.60
    let result = exchange
        .place_limit_order("TEST", "alice", 1, Side::Sell, dec!(0.60), dec!(100), 0)
        .unwrap();
    assert!(result.resting);
    assert!(result.trades.is_empty());

    // Bob buys 50 YES at $0.65
    let result = exchange
        .place_limit_order("TEST", "bob", 1, Side::Buy, dec!(0.65), dec!(50), 0)
        .unwrap();
    assert_eq!(result.trades.len(), 1);
    assert_eq!(result.trades[0].size, dec!(50));
    assert_eq!(result.trades[0].price, dec!(0.60)); // Maker's price
    assert_eq!(result.trades[0].match_type, MatchType::Complementary);
    assert!(!result.resting);
}

#[test]
fn test_mint_match() {
    let mut exchange = Exchange::new();
    exchange.create_market("TEST", 1, 2);

    // Alice buys YES at $0.60
    let result = exchange
        .place_limit_order("TEST", "alice", 1, Side::Buy, dec!(0.60), dec!(100), 0)
        .unwrap();
    assert!(result.resting);

    // Bob buys NO at $0.50 (0.60 + 0.50 = 1.10 >= 1.0)
    let result = exchange
        .place_limit_order("TEST", "bob", 2, Side::Buy, dec!(0.50), dec!(100), 0)
        .unwrap();
    assert_eq!(result.trades.len(), 1);
    assert_eq!(result.trades[0].match_type, MatchType::Mint);
    assert_eq!(result.trades[0].size, dec!(100));
}

#[test]
fn test_mint_no_match_insufficient_prices() {
    let mut exchange = Exchange::new();
    exchange.create_market("TEST", 1, 2);

    // Alice buys YES at $0.40
    exchange
        .place_limit_order("TEST", "alice", 1, Side::Buy, dec!(0.40), dec!(100), 0)
        .unwrap();

    // Bob buys NO at $0.50 (0.40 + 0.50 = 0.90 < 1.0, no match)
    let result = exchange
        .place_limit_order("TEST", "bob", 2, Side::Buy, dec!(0.50), dec!(100), 0)
        .unwrap();
    assert!(result.trades.is_empty());
    assert!(result.resting);
}

#[test]
fn test_merge_match() {
    let mut exchange = Exchange::new();
    exchange.create_market("TEST", 1, 2);

    // Alice sells YES at $0.40
    exchange
        .place_limit_order("TEST", "alice", 1, Side::Sell, dec!(0.40), dec!(100), 0)
        .unwrap();

    // Bob sells NO at $0.50 (0.40 + 0.50 = 0.90 <= 1.0)
    let result = exchange
        .place_limit_order("TEST", "bob", 2, Side::Sell, dec!(0.50), dec!(100), 0)
        .unwrap();
    assert_eq!(result.trades.len(), 1);
    assert_eq!(result.trades[0].match_type, MatchType::Merge);
}

#[test]
fn test_merge_no_match_excessive_prices() {
    let mut exchange = Exchange::new();
    exchange.create_market("TEST", 1, 2);

    // Alice sells YES at $0.60
    exchange
        .place_limit_order("TEST", "alice", 1, Side::Sell, dec!(0.60), dec!(100), 0)
        .unwrap();

    // Bob sells NO at $0.50 (0.60 + 0.50 = 1.10 > 1.0, no match)
    let result = exchange
        .place_limit_order("TEST", "bob", 2, Side::Sell, dec!(0.50), dec!(100), 0)
        .unwrap();
    assert!(result.trades.is_empty());
    assert!(result.resting);
}

#[test]
fn test_partial_fill() {
    let mut exchange = Exchange::new();
    exchange.create_market("TEST", 1, 2);

    // Alice sells 100 YES at $0.50
    exchange
        .place_limit_order("TEST", "alice", 1, Side::Sell, dec!(0.50), dec!(100), 0)
        .unwrap();

    // Bob buys only 30 YES at $0.55
    let result = exchange
        .place_limit_order("TEST", "bob", 1, Side::Buy, dec!(0.55), dec!(30), 0)
        .unwrap();
    assert_eq!(result.trades.len(), 1);
    assert_eq!(result.trades[0].size, dec!(30));
    assert!(!result.resting);

    // Check remaining on book
    let book = exchange.get_orderbook("TEST", 1).unwrap();
    assert_eq!(book.asks.len(), 1);
    assert_eq!(book.asks[0], (dec!(0.50), dec!(70)));
}

#[test]
fn test_price_priority() {
    let mut exchange = Exchange::new();
    exchange.create_market("TEST", 1, 2);

    // Multiple sellers at different prices
    exchange
        .place_limit_order("TEST", "s1", 1, Side::Sell, dec!(0.60), dec!(50), 0)
        .unwrap();
    exchange
        .place_limit_order("TEST", "s2", 1, Side::Sell, dec!(0.55), dec!(50), 0)
        .unwrap();
    exchange
        .place_limit_order("TEST", "s3", 1, Side::Sell, dec!(0.58), dec!(50), 0)
        .unwrap();

    // Buyer takes 80 at $0.65
    let result = exchange
        .place_limit_order("TEST", "buyer", 1, Side::Buy, dec!(0.65), dec!(80), 0)
        .unwrap();

    // Should fill best prices first: 50 @ 0.55, then 30 @ 0.58
    assert_eq!(result.trades.len(), 2);
    assert_eq!(result.trades[0].price, dec!(0.55));
    assert_eq!(result.trades[0].size, dec!(50));
    assert_eq!(result.trades[1].price, dec!(0.58));
    assert_eq!(result.trades[1].size, dec!(30));
}

#[test]
fn test_time_priority() {
    let mut exchange = Exchange::new();
    exchange.create_market("TEST", 1, 2);

    // Two sellers at same price
    let r1 = exchange
        .place_limit_order("TEST", "first", 1, Side::Sell, dec!(0.50), dec!(50), 0)
        .unwrap();
    let r2 = exchange
        .place_limit_order("TEST", "second", 1, Side::Sell, dec!(0.50), dec!(50), 0)
        .unwrap();

    let first_id = r1.taker_order_id;
    let second_id = r2.taker_order_id;

    // Buyer takes 60
    let result = exchange
        .place_limit_order("TEST", "buyer", 1, Side::Buy, dec!(0.55), dec!(60), 0)
        .unwrap();

    // Should fill first order completely, then partial second
    assert_eq!(result.trades.len(), 2);
    assert_eq!(result.trades[0].maker_order_id, first_id);
    assert_eq!(result.trades[0].size, dec!(50));
    assert_eq!(result.trades[1].maker_order_id, second_id);
    assert_eq!(result.trades[1].size, dec!(10));
}

#[test]
fn test_fee_calculation() {
    let mut exchange = Exchange::new();
    exchange.create_market("TEST", 1, 2);

    // With 1% fee (100 bps)
    exchange
        .place_limit_order("TEST", "maker", 1, Side::Sell, dec!(0.50), dec!(100), 100)
        .unwrap();
    let result = exchange
        .place_limit_order("TEST", "taker", 1, Side::Buy, dec!(0.50), dec!(100), 100)
        .unwrap();

    // At price 0.5: fee = 1% * min(0.5, 0.5) * 100 = 0.5
    assert_eq!(result.trades[0].taker_fee, dec!(0.5));
    assert_eq!(result.trades[0].maker_fee, dec!(0.5));
}

#[test]
fn test_order_cancel() {
    let mut exchange = Exchange::new();
    exchange.create_market("TEST", 1, 2);

    let result = exchange
        .place_limit_order("TEST", "alice", 1, Side::Sell, dec!(0.60), dec!(100), 0)
        .unwrap();
    let order_id = result.taker_order_id.0;

    // Verify on book
    let book = exchange.get_orderbook("TEST", 1).unwrap();
    assert!(!book.asks.is_empty());

    // Cancel
    exchange.cancel_order(order_id).unwrap();

    // Verify removed
    let book = exchange.get_orderbook("TEST", 1).unwrap();
    assert!(book.asks.is_empty());
}

#[test]
fn test_no_crossing() {
    let mut exchange = Exchange::new();
    exchange.create_market("TEST", 1, 2);

    // Alice sells at $0.60
    exchange
        .place_limit_order("TEST", "alice", 1, Side::Sell, dec!(0.60), dec!(100), 0)
        .unwrap();

    // Bob bids at $0.55 (no match)
    let result = exchange
        .place_limit_order("TEST", "bob", 1, Side::Buy, dec!(0.55), dec!(100), 0)
        .unwrap();
    assert!(result.trades.is_empty());
    assert!(result.resting);

    // Both should be on book
    let book = exchange.get_orderbook("TEST", 1).unwrap();
    assert_eq!(book.bids.len(), 1);
    assert_eq!(book.asks.len(), 1);
}
