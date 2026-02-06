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
