use clob_rs::{Exchange, MatchType, MultiExchange, Side};
use rust_decimal::Decimal;
use rust_decimal_macros::dec;

fn main() {
    println!("=== CLOB Matching Engine Demo ===\n");

    // Part 1: Binary Market
    demo_binary_market();

    // Part 2: Multi-Outcome Market
    demo_multi_outcome_market();
}

fn demo_binary_market() {
    println!("========================================");
    println!("       PART 1: BINARY MARKET (YES/NO)");
    println!("========================================\n");

    let mut exchange = Exchange::new();

    // Create a binary outcome market: "Will BTC reach $100k in 2025?"
    // YES token ID = 1, NO token ID = 2
    exchange.create_market("BTC_100K", 1, 2);
    println!("Created market: BTC_100K (YES=1, NO=2)\n");

    // ==========================================
    // Demo 1: COMPLEMENTARY Match (BUY vs SELL)
    // ==========================================
    println!("--- Demo 1: COMPLEMENTARY Match ---");

    // Alice sells 100 YES tokens at $0.60
    let result = exchange
        .place_limit_order("BTC_100K", "Alice", 1, Side::Sell, dec!(0.60), dec!(100), 0)
        .unwrap();
    println!(
        "Alice: SELL 100 YES @ $0.60 -> resting: {}, trades: {}",
        result.resting,
        result.trades.len()
    );

    // Bob buys 50 YES tokens at $0.65
    let result = exchange
        .place_limit_order("BTC_100K", "Bob", 1, Side::Buy, dec!(0.65), dec!(50), 0)
        .unwrap();
    println!(
        "Bob: BUY 50 YES @ $0.65 -> matched: {} trades",
        result.trades.len()
    );
    for trade in &result.trades {
        println!(
            "  Trade: {} YES @ ${} ({:?})",
            trade.size, trade.price, trade.match_type
        );
    }

    // Check orderbook
    let book = exchange.get_orderbook("BTC_100K", 1).unwrap();
    println!("YES OrderBook: bids={:?}, asks={:?}\n", book.bids, book.asks);

    // ==========================================
    // Demo 2: MINT Match (BUY YES + BUY NO)
    // ==========================================
    println!("--- Demo 2: MINT Match ---");

    // Clear market for clean demo
    let mut exchange = Exchange::new();
    exchange.create_market("ELECTION", 1, 2);

    // Charlie wants to buy YES at $0.60
    let result = exchange
        .place_limit_order("ELECTION", "Charlie", 1, Side::Buy, dec!(0.60), dec!(100), 0)
        .unwrap();
    println!(
        "Charlie: BUY 100 YES @ $0.60 -> resting: {}",
        result.resting
    );

    // David wants to buy NO at $0.50
    // Since 0.60 + 0.50 = 1.10 >= 1.0, they can MINT!
    let result = exchange
        .place_limit_order("ELECTION", "David", 2, Side::Buy, dec!(0.50), dec!(100), 0)
        .unwrap();
    println!("David: BUY 100 NO @ $0.50 -> matched: {} trades", result.trades.len());
    for trade in &result.trades {
        println!(
            "  Trade: {} tokens @ ${} ({:?})",
            trade.size, trade.price, trade.match_type
        );
        assert_eq!(trade.match_type, MatchType::Mint);
    }
    println!();

    // ==========================================
    // Demo 3: MERGE Match (SELL YES + SELL NO)
    // ==========================================
    println!("--- Demo 3: MERGE Match ---");

    let mut exchange = Exchange::new();
    exchange.create_market("SPORTS", 1, 2);

    // Eve sells YES at $0.40
    let result = exchange
        .place_limit_order("SPORTS", "Eve", 1, Side::Sell, dec!(0.40), dec!(100), 0)
        .unwrap();
    println!("Eve: SELL 100 YES @ $0.40 -> resting: {}", result.resting);

    // Frank sells NO at $0.50
    // Since 0.40 + 0.50 = 0.90 <= 1.0, they can MERGE!
    let result = exchange
        .place_limit_order("SPORTS", "Frank", 2, Side::Sell, dec!(0.50), dec!(100), 0)
        .unwrap();
    println!("Frank: SELL 100 NO @ $0.50 -> matched: {} trades", result.trades.len());
    for trade in &result.trades {
        println!(
            "  Trade: {} tokens @ ${} ({:?})",
            trade.size, trade.price, trade.match_type
        );
        assert_eq!(trade.match_type, MatchType::Merge);
    }
    println!();

    // ==========================================
    // Demo 4: Partial Fill
    // ==========================================
    println!("--- Demo 4: Partial Fill ---");

    let mut exchange = Exchange::new();
    exchange.create_market("PARTIAL", 1, 2);

    // Grace sells 100 YES at $0.50
    exchange
        .place_limit_order("PARTIAL", "Grace", 1, Side::Sell, dec!(0.50), dec!(100), 0)
        .unwrap();
    println!("Grace: SELL 100 YES @ $0.50");

    // Henry buys only 30 YES at $0.55
    let result = exchange
        .place_limit_order("PARTIAL", "Henry", 1, Side::Buy, dec!(0.55), dec!(30), 0)
        .unwrap();
    println!(
        "Henry: BUY 30 YES @ $0.55 -> filled: {}, resting: {}",
        result.total_filled(),
        result.resting
    );

    // Check remaining on book
    let book = exchange.get_orderbook("PARTIAL", 1).unwrap();
    println!("Remaining asks: {:?}", book.asks);
    assert_eq!(book.asks[0].1, dec!(70)); // 70 remaining
    println!();

    // ==========================================
    // Demo 5: Price Priority
    // ==========================================
    println!("--- Demo 5: Price Priority ---");

    let mut exchange = Exchange::new();
    exchange.create_market("PRIORITY", 1, 2);

    // Multiple sellers at different prices
    exchange
        .place_limit_order("PRIORITY", "Seller1", 1, Side::Sell, dec!(0.60), dec!(50), 0)
        .unwrap();
    exchange
        .place_limit_order("PRIORITY", "Seller2", 1, Side::Sell, dec!(0.55), dec!(50), 0)
        .unwrap();
    exchange
        .place_limit_order("PRIORITY", "Seller3", 1, Side::Sell, dec!(0.58), dec!(50), 0)
        .unwrap();
    println!("Sellers: @0.60, @0.55, @0.58");

    // Buyer takes 80 at $0.65
    let result = exchange
        .place_limit_order("PRIORITY", "Buyer", 1, Side::Buy, dec!(0.65), dec!(80), 0)
        .unwrap();
    println!("Buyer: BUY 80 @ $0.65 -> {} trades", result.trades.len());
    for trade in &result.trades {
        println!("  Filled {} @ ${}", trade.size, trade.price);
    }
    // Should fill: 50 @ 0.55, then 30 @ 0.58
    println!();

    // ==========================================
    // Demo 6: Fee Calculation
    // ==========================================
    println!("--- Demo 6: Fee Calculation ---");

    let mut exchange = Exchange::new();
    exchange.create_market("FEES", 1, 2);

    // With 1% fee (100 bps)
    exchange
        .place_limit_order("FEES", "Maker", 1, Side::Sell, dec!(0.50), dec!(100), 100)
        .unwrap();
    let result = exchange
        .place_limit_order("FEES", "Taker", 1, Side::Buy, dec!(0.50), dec!(100), 100)
        .unwrap();

    println!("Trade at price $0.50 with 1% fee:");
    for trade in &result.trades {
        // At price 0.5: fee = 1% * min(0.5, 0.5) * 100 = 0.5
        println!(
            "  Taker fee: ${}, Maker fee: ${}",
            trade.taker_fee, trade.maker_fee
        );
    }
    println!();

    // ==========================================
    // Demo 7: Order Cancellation
    // ==========================================
    println!("--- Demo 7: Order Cancellation ---");

    let mut exchange = Exchange::new();
    exchange.create_market("CANCEL", 1, 2);

    let result = exchange
        .place_limit_order("CANCEL", "Ivan", 1, Side::Sell, dec!(0.60), dec!(100), 0)
        .unwrap();
    let order_id = result.taker_order_id.0;
    println!("Ivan placed order #{}", order_id);

    let book = exchange.get_orderbook("CANCEL", 1).unwrap();
    println!("Before cancel: asks = {:?}", book.asks);

    let cancelled = exchange.cancel_order(order_id).unwrap();
    println!("Cancelled order #{}: {:?}", order_id, cancelled.status);

    let book = exchange.get_orderbook("CANCEL", 1).unwrap();
    println!("After cancel: asks = {:?}", book.asks);

    println!("\n=== Binary Market Demo Complete ===\n");
}

fn demo_multi_outcome_market() {
    println!("========================================");
    println!("   PART 2: MULTI-OUTCOME MARKET (NegRisk)");
    println!("========================================\n");

    let mut exchange = MultiExchange::new();

    // Create election market: "Who will win the 2024 election?"
    exchange.create_market("ELECTION_2024");
    println!("Created multi-outcome market: ELECTION_2024\n");

    // Add 4 candidates
    let (yes_alice, no_alice) = exchange.add_question("ELECTION_2024", 100).unwrap();
    let (yes_bob, no_bob) = exchange.add_question("ELECTION_2024", 100).unwrap();
    let (yes_carol, no_carol) = exchange.add_question("ELECTION_2024", 100).unwrap();
    let (yes_dave, no_dave) = exchange.add_question("ELECTION_2024", 100).unwrap();

    println!("Added 4 candidates:");
    println!("  Alice: YES={}, NO={}", yes_alice, no_alice);
    println!("  Bob:   YES={}, NO={}", yes_bob, no_bob);
    println!("  Carol: YES={}, NO={}", yes_carol, no_carol);
    println!("  Dave:  YES={}, NO={}", yes_dave, no_dave);
    println!();

    // ==========================================
    // Demo 1: Trading on different outcomes
    // ==========================================
    println!("--- Demo 1: Trading Different Outcomes ---");

    // Trader 1 thinks Alice will win - buys YES_ALICE
    let result = exchange
        .place_limit_order(
            "ELECTION_2024",
            "Trader1",
            yes_alice,
            Side::Buy,
            dec!(0.35),
            dec!(100),
            0,
        )
        .unwrap();
    println!("Trader1: BUY 100 YES_Alice @ $0.35 -> resting: {}", result.resting);

    // Trader 2 thinks Bob will win - buys YES_BOB
    let result = exchange
        .place_limit_order(
            "ELECTION_2024",
            "Trader2",
            yes_bob,
            Side::Buy,
            dec!(0.25),
            dec!(100),
            0,
        )
        .unwrap();
    println!("Trader2: BUY 100 YES_Bob @ $0.25 -> resting: {}", result.resting);

    // Trader 3 thinks Carol will win - buys YES_CAROL
    let result = exchange
        .place_limit_order(
            "ELECTION_2024",
            "Trader3",
            yes_carol,
            Side::Buy,
            dec!(0.30),
            dec!(100),
            0,
        )
        .unwrap();
    println!("Trader3: BUY 100 YES_Carol @ $0.30 -> resting: {}", result.resting);
    println!();

    // ==========================================
    // Demo 2: MINT match within a question
    // ==========================================
    println!("--- Demo 2: MINT Match (YES + NO Buyers) ---");

    // Clear exchange for clean demo
    let mut exchange = MultiExchange::new();
    exchange.create_market("MINT_DEMO");
    let (yes_id, no_id) = exchange.add_question("MINT_DEMO", 200).unwrap();
    println!("Market: Will Team X win? YES={}, NO={}", yes_id, no_id);

    // Trader A wants to buy YES at $0.60
    let result = exchange
        .place_limit_order("MINT_DEMO", "TraderA", yes_id, Side::Buy, dec!(0.60), dec!(100), 0)
        .unwrap();
    println!("TraderA: BUY 100 YES @ $0.60 -> resting: {}", result.resting);

    // Trader B wants to buy NO at $0.50
    // 0.60 + 0.50 = 1.10 >= 1.0, so they can MINT!
    let result = exchange
        .place_limit_order("MINT_DEMO", "TraderB", no_id, Side::Buy, dec!(0.50), dec!(100), 0)
        .unwrap();
    println!("TraderB: BUY 100 NO @ $0.50 -> matched: {} trades", result.trades.len());
    for trade in &result.trades {
        println!(
            "  Trade: {} tokens @ ${} ({:?})",
            trade.size, trade.price, trade.match_type
        );
    }
    println!();

    // ==========================================
    // Demo 3: Price discovery across outcomes
    // ==========================================
    println!("--- Demo 3: Price Discovery ---");

    let mut exchange = MultiExchange::new();
    exchange.create_market("PRICE_DISCOVERY");

    let tokens: Vec<_> = (0..4)
        .map(|_| exchange.add_question("PRICE_DISCOVERY", 300).unwrap())
        .collect();

    println!("4 outcomes with implied probabilities:");

    // Place orders at different price levels
    let prices = [dec!(0.40), dec!(0.25), dec!(0.20), dec!(0.15)];
    let names = ["Outcome A", "Outcome B", "Outcome C", "Outcome D"];

    for (i, ((yes_id, _), price)) in tokens.iter().zip(prices.iter()).enumerate() {
        exchange
            .place_limit_order(
                "PRICE_DISCOVERY",
                &format!("MM_{}", i),
                *yes_id,
                Side::Sell,
                *price,
                dec!(1000),
                0,
            )
            .unwrap();
        println!("  {}: Best Ask @ ${} ({:.0}% implied probability)", names[i], price, price * dec!(100));
    }

    let total: Decimal = prices.iter().sum();
    println!("\n  Total probability: {:.0}% (should be ~100%)", total * dec!(100));
    println!();

    // ==========================================
    // Demo 4: Market Determination
    // ==========================================
    println!("--- Demo 4: Market Determination ---");

    let mut exchange = MultiExchange::new();
    exchange.create_market("FINAL_RESULT");
    let tokens: Vec<_> = (0..3)
        .map(|_| exchange.add_question("FINAL_RESULT", 400).unwrap())
        .collect();

    println!("3-outcome market created");
    println!("  Outcome 0 (YES={})", tokens[0].0);
    println!("  Outcome 1 (YES={})", tokens[1].0);
    println!("  Outcome 2 (YES={})", tokens[2].0);

    // Determine: Outcome 1 wins!
    exchange.determine("FINAL_RESULT", 1).unwrap();

    let market = exchange.get_market("FINAL_RESULT").unwrap();
    println!("\nMarket determined: {}", market.determined);
    println!("Winning outcome: {}", market.result_index.unwrap());
    println!();

    // Try to determine again (should fail)
    let result = exchange.determine("FINAL_RESULT", 2);
    match result {
        Ok(_) => println!("Unexpected: should have failed"),
        Err(e) => println!("Correctly prevented double-determination: {}", e),
    }

    println!("\n=== Multi-Outcome Market Demo Complete ===");
}
