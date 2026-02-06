use rust_decimal::Decimal;
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use super::calculator::{calculate_fee, is_crossing};
use crate::error::{ClobError, Result};
use crate::orderbook::Market;
use crate::types::order::{Order, OrderId, OrderStatus, Side, TokenId};
use crate::types::trade::{Fill, MatchType, Trade};

/// Match result
#[derive(Debug, Clone)]
pub struct MatchResult {
    pub taker_order_id: OrderId,
    pub trades: Vec<Trade>,
    pub fills: Vec<Fill>,
    pub resting: bool,
}

impl MatchResult {
    pub fn new(taker_order_id: OrderId) -> Self {
        Self {
            taker_order_id,
            trades: Vec::new(),
            fills: Vec::new(),
            resting: false,
        }
    }

    pub fn total_filled(&self) -> Decimal {
        self.fills.iter().map(|f| f.fill_amount).sum()
    }
}

/// OrderBook snapshot
#[derive(Debug, Clone)]
pub struct OrderBookSnapshot {
    pub bids: Vec<(Decimal, Decimal)>,
    pub asks: Vec<(Decimal, Decimal)>,
}

/// Core matching engine
pub struct MatchingEngine {
    markets: HashMap<String, Market>,
    orders: HashMap<OrderId, (String, Order)>,
    next_order_id: u64,
    next_trade_id: u64,
}

impl MatchingEngine {
    pub fn new() -> Self {
        Self {
            markets: HashMap::new(),
            orders: HashMap::new(),
            next_order_id: 1,
            next_trade_id: 1,
        }
    }

    /// Register a new market
    pub fn register_market(&mut self, id: String, yes_token_id: TokenId, no_token_id: TokenId) {
        let market = Market::new(id.clone(), yes_token_id, no_token_id);
        self.markets.insert(id, market);
    }

    /// Submit a new order
    pub fn submit_order(
        &mut self,
        market_id: &str,
        maker: String,
        token_id: TokenId,
        side: Side,
        price: Decimal,
        size: Decimal,
        fee_rate_bps: u32,
    ) -> Result<MatchResult> {
        if price <= Decimal::ZERO || price > Decimal::ONE {
            return Err(ClobError::InvalidPrice(format!(
                "Price must be between 0 and 1, got {}",
                price
            )));
        }
        if size <= Decimal::ZERO {
            return Err(ClobError::InvalidSize);
        }

        let market = self
            .markets
            .get(market_id)
            .ok_or_else(|| ClobError::MarketNotFound(market_id.to_string()))?;
        if !market.contains_token(token_id) {
            return Err(ClobError::TokenNotInMarket(token_id.0));
        }

        let order_id = OrderId(self.next_order_id);
        self.next_order_id += 1;

        let order = Order::new(
            order_id,
            maker,
            token_id,
            side,
            price,
            size,
            fee_rate_bps,
            0,
        );

        self.match_order(market_id, order)
    }

    /// Core matching logic
    fn match_order(&mut self, market_id: &str, mut taker_order: Order) -> Result<MatchResult> {
        let mut result = MatchResult::new(taker_order.id);

        // Phase 1: COMPLEMENTARY match
        self.match_complementary(market_id, &mut taker_order, &mut result)?;

        // Phase 2: MINT/MERGE match
        if taker_order.remaining > Decimal::ZERO {
            self.match_complement(market_id, &mut taker_order, &mut result)?;
        }

        // Phase 3: Add remaining to book
        if taker_order.remaining > Decimal::ZERO && taker_order.is_active() {
            let market = self.markets.get_mut(market_id).unwrap();
            let book = market.book_mut(taker_order.token_id).unwrap();
            let order_clone = taker_order.clone();
            book.add_order(taker_order);
            self.orders
                .insert(order_clone.id, (market_id.to_string(), order_clone));
            result.resting = true;
        }

        Ok(result)
    }

    /// Match against same-token opposing orders (BUY vs SELL)
    fn match_complementary(
        &mut self,
        market_id: &str,
        taker_order: &mut Order,
        result: &mut MatchResult,
    ) -> Result<()> {
        loop {
            if taker_order.remaining.is_zero() {
                break;
            }

            // Extract matching info without holding mutable borrow
            let match_info = {
                let market = self.markets.get_mut(market_id).unwrap();
                let book = market.book_mut(taker_order.token_id).unwrap();

                let level = match taker_order.side {
                    Side::Buy => book.best_ask_level_mut(),
                    Side::Sell => book.best_bid_level_mut(),
                };

                let level = match level {
                    Some(l) => l,
                    None => break,
                };

                let maker_order = match level.front_mut() {
                    Some(o) => o,
                    None => break,
                };

                if !is_crossing(taker_order, maker_order) {
                    break;
                }

                // Calculate match
                let size = taker_order.remaining.min(maker_order.remaining);
                let price = maker_order.price;
                let taker_fee = calculate_fee(taker_order.fee_rate_bps, price, size);
                let maker_fee = calculate_fee(maker_order.fee_rate_bps, price, size);
                let maker_id = maker_order.id;
                let maker_token_id = maker_order.token_id;

                // Update maker order
                maker_order.fill(size);
                let maker_filled = !maker_order.is_active();
                level.update_total();

                // Remove if filled
                if maker_filled {
                    level.pop_front();
                }

                Some((
                    maker_id,
                    maker_token_id,
                    price,
                    size,
                    taker_fee,
                    maker_fee,
                    maker_filled,
                ))
            };

            let (maker_id, maker_token_id, price, size, taker_fee, maker_fee, maker_filled) =
                match match_info {
                    Some(info) => info,
                    None => break,
                };

            // Update taker
            taker_order.fill(size);

            // Create trade
            let trade = self.create_trade(
                taker_order.id,
                maker_id,
                maker_token_id,
                MatchType::Complementary,
                price,
                size,
                taker_order.side,
                taker_fee,
                maker_fee,
            );
            result.trades.push(trade);
            result.fills.push(Fill {
                order_id: maker_id,
                fill_amount: size,
                fill_price: price,
                fee: maker_fee,
            });

            // Clean up
            if maker_filled {
                let market = self.markets.get_mut(market_id).unwrap();
                let book = market.book_mut(maker_token_id).unwrap();
                book.remove_from_index(maker_id);
                self.orders.remove(&maker_id);

                // Remove empty level
                match taker_order.side {
                    Side::Buy => book.remove_empty_best_ask(),
                    Side::Sell => book.remove_empty_best_bid(),
                }
            }
        }

        Ok(())
    }

    /// Match against complement token orders (MINT or MERGE)
    fn match_complement(
        &mut self,
        market_id: &str,
        taker_order: &mut Order,
        result: &mut MatchResult,
    ) -> Result<()> {
        let match_type = match taker_order.side {
            Side::Buy => MatchType::Mint,
            Side::Sell => MatchType::Merge,
        };

        loop {
            if taker_order.remaining.is_zero() {
                break;
            }

            let match_info = {
                let market = self.markets.get_mut(market_id).unwrap();
                let complement_token = market.complement(taker_order.token_id).unwrap();
                let complement_book = market.book_mut(complement_token).unwrap();

                let level = match taker_order.side {
                    Side::Buy => complement_book.best_bid_level_mut(),
                    Side::Sell => complement_book.best_ask_level_mut(),
                };

                let level = match level {
                    Some(l) => l,
                    None => break,
                };

                let maker_order = match level.front_mut() {
                    Some(o) => o,
                    None => break,
                };

                if !is_crossing(taker_order, maker_order) {
                    break;
                }

                let size = taker_order.remaining.min(maker_order.remaining);
                let price = (taker_order.price + maker_order.price) / Decimal::from(2);
                let taker_fee = calculate_fee(taker_order.fee_rate_bps, taker_order.price, size);
                let maker_fee = calculate_fee(maker_order.fee_rate_bps, maker_order.price, size);
                let maker_id = maker_order.id;

                maker_order.fill(size);
                let maker_filled = !maker_order.is_active();
                level.update_total();

                if maker_filled {
                    level.pop_front();
                }

                Some((
                    maker_id,
                    complement_token,
                    price,
                    size,
                    taker_fee,
                    maker_fee,
                    maker_filled,
                ))
            };

            let (maker_id, complement_token, price, size, taker_fee, maker_fee, maker_filled) =
                match match_info {
                    Some(info) => info,
                    None => break,
                };

            taker_order.fill(size);

            let trade = self.create_trade(
                taker_order.id,
                maker_id,
                taker_order.token_id,
                match_type,
                price,
                size,
                taker_order.side,
                taker_fee,
                maker_fee,
            );
            result.trades.push(trade);
            result.fills.push(Fill {
                order_id: maker_id,
                fill_amount: size,
                fill_price: price,
                fee: maker_fee,
            });

            if maker_filled {
                let market = self.markets.get_mut(market_id).unwrap();
                let complement_book = market.book_mut(complement_token).unwrap();
                complement_book.remove_from_index(maker_id);
                self.orders.remove(&maker_id);

                match taker_order.side {
                    Side::Buy => complement_book.remove_empty_best_bid(),
                    Side::Sell => complement_book.remove_empty_best_ask(),
                }
            }
        }

        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn create_trade(
        &mut self,
        taker_id: OrderId,
        maker_id: OrderId,
        token_id: TokenId,
        match_type: MatchType,
        price: Decimal,
        size: Decimal,
        taker_side: Side,
        taker_fee: Decimal,
        maker_fee: Decimal,
    ) -> Trade {
        let id = self.next_trade_id;
        self.next_trade_id += 1;

        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();

        Trade {
            id,
            taker_order_id: taker_id,
            maker_order_id: maker_id,
            token_id,
            match_type,
            price,
            size,
            taker_side,
            taker_fee,
            maker_fee,
            timestamp,
        }
    }

    /// Cancel an order
    pub fn cancel_order(&mut self, order_id: OrderId) -> Result<Order> {
        let (market_id, _) = self
            .orders
            .remove(&order_id)
            .ok_or(ClobError::OrderNotFound(order_id))?;

        let market = self.markets.get_mut(&market_id).unwrap();

        if let Some(mut order) = market.yes_book.remove_order(order_id) {
            order.status = OrderStatus::Cancelled;
            return Ok(order);
        }
        if let Some(mut order) = market.no_book.remove_order(order_id) {
            order.status = OrderStatus::Cancelled;
            return Ok(order);
        }

        Err(ClobError::OrderNotFound(order_id))
    }

    /// Get order book snapshot
    pub fn get_orderbook(&self, market_id: &str, token_id: TokenId) -> Result<OrderBookSnapshot> {
        let market = self
            .markets
            .get(market_id)
            .ok_or_else(|| ClobError::MarketNotFound(market_id.to_string()))?;

        let book = if token_id == market.yes_token_id {
            &market.yes_book
        } else if token_id == market.no_token_id {
            &market.no_book
        } else {
            return Err(ClobError::TokenNotInMarket(token_id.0));
        };

        Ok(OrderBookSnapshot {
            bids: book.bids_snapshot(),
            asks: book.asks_snapshot(),
        })
    }

    /// Get order by ID
    pub fn get_order(&self, order_id: OrderId) -> Option<&Order> {
        self.orders.get(&order_id).map(|(_, o)| o)
    }
}

impl Default for MatchingEngine {
    fn default() -> Self {
        Self::new()
    }
}
