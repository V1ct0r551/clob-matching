use clob_rs::{MatchType, MultiExchange, Side};
use rust_decimal_macros::dec;

#[test]
fn test_multi_outcome_market_creation() {
    let mut exchange = MultiExchange::new();
    exchange.create_market("ELECTION");

    let (yes_a, no_a) = exchange.add_question("ELECTION", 100).unwrap();
    let (yes_b, no_b) = exchange.add_question("ELECTION", 100).unwrap();
    let (yes_c, no_c) = exchange.add_question("ELECTION", 100).unwrap();

    assert_eq!(exchange.question_count("ELECTION").unwrap(), 3);

    // Verify token IDs
    assert_eq!(yes_a, 100);
    assert_eq!(no_a, 101);
    assert_eq!(yes_b, 102);
    assert_eq!(no_b, 103);
    assert_eq!(yes_c, 104);
    assert_eq!(no_c, 105);
}

#[test]
fn test_multi_outcome_complementary_match() {
    let mut exchange = MultiExchange::new();
    exchange.create_market("TEST");
    let (yes_id, _no_id) = exchange.add_question("TEST", 100).unwrap();

    // Alice sells YES
    let result = exchange
        .place_limit_order("TEST", "alice", yes_id, Side::Sell, dec!(0.60), dec!(100), 0)
        .unwrap();
    assert!(result.resting);

    // Bob buys YES
    let result = exchange
        .place_limit_order("TEST", "bob", yes_id, Side::Buy, dec!(0.65), dec!(50), 0)
        .unwrap();
    assert_eq!(result.trades.len(), 1);
    assert_eq!(result.trades[0].size, dec!(50));
    assert_eq!(result.trades[0].price, dec!(0.60));
    assert_eq!(result.trades[0].match_type, MatchType::Complementary);
}

#[test]
fn test_multi_outcome_mint_match() {
    let mut exchange = MultiExchange::new();
    exchange.create_market("TEST");
    let (yes_id, no_id) = exchange.add_question("TEST", 100).unwrap();

    // Alice buys YES at 0.60
    exchange
        .place_limit_order("TEST", "alice", yes_id, Side::Buy, dec!(0.60), dec!(100), 0)
        .unwrap();

    // Bob buys NO at 0.50 (0.60 + 0.50 = 1.10 >= 1.0)
    let result = exchange
        .place_limit_order("TEST", "bob", no_id, Side::Buy, dec!(0.50), dec!(100), 0)
        .unwrap();

    assert_eq!(result.trades.len(), 1);
    assert_eq!(result.trades[0].match_type, MatchType::Mint);
    assert_eq!(result.trades[0].size, dec!(100));
}

#[test]
fn test_multi_outcome_merge_match() {
    let mut exchange = MultiExchange::new();
    exchange.create_market("TEST");
    let (yes_id, no_id) = exchange.add_question("TEST", 100).unwrap();

    // Alice sells YES at 0.40
    exchange
        .place_limit_order("TEST", "alice", yes_id, Side::Sell, dec!(0.40), dec!(100), 0)
        .unwrap();

    // Bob sells NO at 0.50 (0.40 + 0.50 = 0.90 <= 1.0)
    let result = exchange
        .place_limit_order("TEST", "bob", no_id, Side::Sell, dec!(0.50), dec!(100), 0)
        .unwrap();

    assert_eq!(result.trades.len(), 1);
    assert_eq!(result.trades[0].match_type, MatchType::Merge);
}

#[test]
fn test_multi_outcome_different_questions() {
    let mut exchange = MultiExchange::new();
    exchange.create_market("ELECTION");

    // 3 candidates
    let (yes_a, _) = exchange.add_question("ELECTION", 100).unwrap();
    let (yes_b, _) = exchange.add_question("ELECTION", 100).unwrap();
    let (yes_c, _) = exchange.add_question("ELECTION", 100).unwrap();

    // Each trader bets on different outcome
    let r1 = exchange
        .place_limit_order("ELECTION", "t1", yes_a, Side::Buy, dec!(0.40), dec!(100), 0)
        .unwrap();
    let r2 = exchange
        .place_limit_order("ELECTION", "t2", yes_b, Side::Buy, dec!(0.35), dec!(100), 0)
        .unwrap();
    let r3 = exchange
        .place_limit_order("ELECTION", "t3", yes_c, Side::Buy, dec!(0.25), dec!(100), 0)
        .unwrap();

    // All should be resting (different questions don't match)
    assert!(r1.resting);
    assert!(r2.resting);
    assert!(r3.resting);
    assert!(r1.trades.is_empty());
    assert!(r2.trades.is_empty());
    assert!(r3.trades.is_empty());
}

#[test]
fn test_multi_outcome_determination() {
    let mut exchange = MultiExchange::new();
    exchange.create_market("FINAL");
    exchange.add_question("FINAL", 100).unwrap();
    exchange.add_question("FINAL", 100).unwrap();
    exchange.add_question("FINAL", 100).unwrap();

    // Determine outcome 1 wins
    exchange.determine("FINAL", 1).unwrap();

    let market = exchange.get_market("FINAL").unwrap();
    assert!(market.determined);
    assert_eq!(market.result_index, Some(1));

    // Can't determine twice
    assert!(exchange.determine("FINAL", 2).is_err());
}

#[test]
fn test_multi_outcome_orderbook() {
    let mut exchange = MultiExchange::new();
    exchange.create_market("TEST");
    let (yes_id, no_id) = exchange.add_question("TEST", 100).unwrap();

    // Place some orders
    exchange
        .place_limit_order("TEST", "s1", yes_id, Side::Sell, dec!(0.60), dec!(100), 0)
        .unwrap();
    exchange
        .place_limit_order("TEST", "s2", yes_id, Side::Sell, dec!(0.55), dec!(50), 0)
        .unwrap();
    exchange
        .place_limit_order("TEST", "b1", yes_id, Side::Buy, dec!(0.45), dec!(75), 0)
        .unwrap();

    let (bids, asks) = exchange.get_orderbook("TEST", yes_id).unwrap();

    assert_eq!(bids.len(), 1);
    assert_eq!(bids[0], (dec!(0.45), dec!(75)));

    assert_eq!(asks.len(), 2);
    // Best ask first (lowest price)
    assert_eq!(asks[0], (dec!(0.55), dec!(50)));
    assert_eq!(asks[1], (dec!(0.60), dec!(100)));

    // NO token orderbook should be empty
    let (bids, asks) = exchange.get_orderbook("TEST", no_id).unwrap();
    assert!(bids.is_empty());
    assert!(asks.is_empty());
}

#[test]
fn test_multi_outcome_cancel() {
    let mut exchange = MultiExchange::new();
    exchange.create_market("TEST");
    let (yes_id, _) = exchange.add_question("TEST", 100).unwrap();

    let result = exchange
        .place_limit_order("TEST", "alice", yes_id, Side::Sell, dec!(0.60), dec!(100), 0)
        .unwrap();
    let order_id = result.taker_order_id.0;

    // Verify on book
    let (_, asks) = exchange.get_orderbook("TEST", yes_id).unwrap();
    assert!(!asks.is_empty());

    // Cancel
    exchange.cancel_order(order_id).unwrap();

    // Verify removed
    let (_, asks) = exchange.get_orderbook("TEST", yes_id).unwrap();
    assert!(asks.is_empty());
}

// ============================================================================
// Cross-Question Conversion Tests (NegRisk Core Feature)
// ============================================================================

/// Test basic cross-question conversion: BUY YES_C matches SELL NO_A + SELL NO_B
/// In a 3-candidate market: NO_A + NO_B = YES_C + $1
#[test]
fn test_cross_question_convert_basic() {
    let mut exchange = MultiExchange::new();
    exchange.create_market("ELECTION");

    // 3 candidates: A, B, C
    let (yes_a, no_a) = exchange.add_question("ELECTION", 100).unwrap();
    let (yes_b, no_b) = exchange.add_question("ELECTION", 100).unwrap();
    let (yes_c, _no_c) = exchange.add_question("ELECTION", 100).unwrap();

    // Sellers: SELL NO_A @ 0.35, SELL NO_B @ 0.35
    // Total NO price = 0.70, implied YES_C price = 1 - 0.70 = 0.30
    exchange
        .place_limit_order("ELECTION", "seller_a", no_a, Side::Sell, dec!(0.35), dec!(100), 0)
        .unwrap();
    exchange
        .place_limit_order("ELECTION", "seller_b", no_b, Side::Sell, dec!(0.35), dec!(100), 0)
        .unwrap();

    // Buyer: BUY YES_C @ 0.30 (should trigger conversion)
    let result = exchange
        .place_limit_order("ELECTION", "buyer", yes_c, Side::Buy, dec!(0.30), dec!(50), 0)
        .unwrap();

    // Should have 2 trades (one for each NO seller)
    assert_eq!(result.trades.len(), 2);
    assert_eq!(result.trades[0].match_type, MatchType::Convert);
    assert_eq!(result.trades[1].match_type, MatchType::Convert);

    // Each trade should be for 50 tokens
    assert_eq!(result.trades[0].size, dec!(50));
    assert_eq!(result.trades[1].size, dec!(50));

    // Verify NO orderbooks are partially filled
    let (_, asks_a) = exchange.get_orderbook("ELECTION", no_a).unwrap();
    let (_, asks_b) = exchange.get_orderbook("ELECTION", no_b).unwrap();
    assert_eq!(asks_a[0], (dec!(0.35), dec!(50))); // 100 - 50 remaining
    assert_eq!(asks_b[0], (dec!(0.35), dec!(50)));
}

/// Test conversion doesn't trigger when prices don't cross
#[test]
fn test_cross_question_convert_no_match() {
    let mut exchange = MultiExchange::new();
    exchange.create_market("ELECTION");

    let (yes_a, no_a) = exchange.add_question("ELECTION", 100).unwrap();
    let (_yes_b, no_b) = exchange.add_question("ELECTION", 100).unwrap();
    let (yes_c, _no_c) = exchange.add_question("ELECTION", 100).unwrap();

    // Sellers: SELL NO_A @ 0.40, SELL NO_B @ 0.40
    // Total = 0.80, implied YES_C = 0.20
    exchange
        .place_limit_order("ELECTION", "seller_a", no_a, Side::Sell, dec!(0.40), dec!(100), 0)
        .unwrap();
    exchange
        .place_limit_order("ELECTION", "seller_b", no_b, Side::Sell, dec!(0.40), dec!(100), 0)
        .unwrap();

    // Buyer: BUY YES_C @ 0.15 (< 0.20, should NOT match)
    let result = exchange
        .place_limit_order("ELECTION", "buyer", yes_c, Side::Buy, dec!(0.15), dec!(50), 0)
        .unwrap();

    // No trades, order rests on book
    assert!(result.trades.is_empty());
    assert!(result.resting);
}

/// Test 4-candidate market conversion
#[test]
fn test_cross_question_convert_4_candidates() {
    let mut exchange = MultiExchange::new();
    exchange.create_market("ELECTION");

    // 4 candidates: A, B, C, D
    let (_yes_a, no_a) = exchange.add_question("ELECTION", 100).unwrap();
    let (_yes_b, no_b) = exchange.add_question("ELECTION", 100).unwrap();
    let (_yes_c, no_c) = exchange.add_question("ELECTION", 100).unwrap();
    let (yes_d, _no_d) = exchange.add_question("ELECTION", 100).unwrap();

    // Sellers: NO_A @ 0.25, NO_B @ 0.25, NO_C @ 0.25
    // Total = 0.75, implied YES_D = 0.25
    exchange
        .place_limit_order("ELECTION", "s1", no_a, Side::Sell, dec!(0.25), dec!(100), 0)
        .unwrap();
    exchange
        .place_limit_order("ELECTION", "s2", no_b, Side::Sell, dec!(0.25), dec!(100), 0)
        .unwrap();
    exchange
        .place_limit_order("ELECTION", "s3", no_c, Side::Sell, dec!(0.25), dec!(100), 0)
        .unwrap();

    // Buyer: BUY YES_D @ 0.30 (>= 0.25, should match)
    let result = exchange
        .place_limit_order("ELECTION", "buyer", yes_d, Side::Buy, dec!(0.30), dec!(40), 0)
        .unwrap();

    // Should have 3 trades (one for each NO seller)
    assert_eq!(result.trades.len(), 3);
    for trade in &result.trades {
        assert_eq!(trade.match_type, MatchType::Convert);
        assert_eq!(trade.size, dec!(40));
    }
}

/// Test partial conversion when one NO seller has less quantity
#[test]
fn test_cross_question_convert_partial() {
    let mut exchange = MultiExchange::new();
    exchange.create_market("ELECTION");

    let (_yes_a, no_a) = exchange.add_question("ELECTION", 100).unwrap();
    let (_yes_b, no_b) = exchange.add_question("ELECTION", 100).unwrap();
    let (yes_c, _no_c) = exchange.add_question("ELECTION", 100).unwrap();

    // NO_A has 100, NO_B only has 30
    exchange
        .place_limit_order("ELECTION", "s1", no_a, Side::Sell, dec!(0.35), dec!(100), 0)
        .unwrap();
    exchange
        .place_limit_order("ELECTION", "s2", no_b, Side::Sell, dec!(0.35), dec!(30), 0)
        .unwrap();

    // Buyer wants 50, but can only get 30 (limited by NO_B)
    let result = exchange
        .place_limit_order("ELECTION", "buyer", yes_c, Side::Buy, dec!(0.30), dec!(50), 0)
        .unwrap();

    // Should match 30
    assert_eq!(result.trades.len(), 2);
    assert_eq!(result.trades[0].size, dec!(30));
    assert_eq!(result.trades[1].size, dec!(30));

    // Remaining 20 should rest on YES_C book
    assert!(result.resting);
    let (bids, _) = exchange.get_orderbook("ELECTION", yes_c).unwrap();
    assert_eq!(bids[0], (dec!(0.30), dec!(20)));
}

/// Test conversion combined with other match types
#[test]
fn test_cross_question_convert_with_complementary() {
    let mut exchange = MultiExchange::new();
    exchange.create_market("ELECTION");

    let (_yes_a, no_a) = exchange.add_question("ELECTION", 100).unwrap();
    let (_yes_b, no_b) = exchange.add_question("ELECTION", 100).unwrap();
    let (yes_c, _no_c) = exchange.add_question("ELECTION", 100).unwrap();

    // First: direct seller of YES_C
    exchange
        .place_limit_order("ELECTION", "direct_seller", yes_c, Side::Sell, dec!(0.28), dec!(20), 0)
        .unwrap();

    // Then: NO sellers for conversion
    exchange
        .place_limit_order("ELECTION", "s1", no_a, Side::Sell, dec!(0.35), dec!(100), 0)
        .unwrap();
    exchange
        .place_limit_order("ELECTION", "s2", no_b, Side::Sell, dec!(0.35), dec!(100), 0)
        .unwrap();

    // Buyer wants 50 YES_C @ 0.35
    let result = exchange
        .place_limit_order("ELECTION", "buyer", yes_c, Side::Buy, dec!(0.35), dec!(50), 0)
        .unwrap();

    // Should have:
    // 1. Complementary match: 20 @ 0.28 from direct seller
    // 2. Convert matches: 30 from NO sellers
    assert!(result.trades.len() >= 1);

    let complementary_trades: Vec<_> = result.trades.iter()
        .filter(|t| t.match_type == MatchType::Complementary)
        .collect();
    let convert_trades: Vec<_> = result.trades.iter()
        .filter(|t| t.match_type == MatchType::Convert)
        .collect();

    assert_eq!(complementary_trades.len(), 1);
    assert_eq!(complementary_trades[0].size, dec!(20));

    assert_eq!(convert_trades.len(), 2);
    assert_eq!(convert_trades[0].size, dec!(30));
}
