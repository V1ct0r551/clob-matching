use rust_decimal::Decimal;
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use super::calculator::{calculate_fee, is_crossing};
use crate::error::{ClobError, Result};
use crate::orderbook::MultiOutcomeMarket;
use crate::types::order::{Order, OrderId, OrderStatus, Side, TokenId};
use crate::types::trade::{Fill, MatchType, Trade};

/// Match result for multi-outcome market
#[derive(Debug, Clone)]
pub struct MultiMatchResult {
    pub taker_order_id: OrderId,
    pub trades: Vec<Trade>,
    pub fills: Vec<Fill>,
    pub resting: bool,
}

impl MultiMatchResult {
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

/// Multi-outcome market matching engine (NegRisk style)
pub struct MultiOutcomeEngine {
    markets: HashMap<String, MultiOutcomeMarket>,
    orders: HashMap<OrderId, (String, Order)>,
    next_order_id: u64,
    next_trade_id: u64,
}

impl MultiOutcomeEngine {
    pub fn new() -> Self {
        Self {
            markets: HashMap::new(),
            orders: HashMap::new(),
            next_order_id: 1,
            next_trade_id: 1,
        }
    }

    /// Create a new multi-outcome market
    pub fn create_market(&mut self, market_id: &str) {
        let market = MultiOutcomeMarket::new(market_id.to_string());
        self.markets.insert(market_id.to_string(), market);
    }

    /// Add a question (outcome) to the market
    /// Returns (yes_token_id, no_token_id)
    pub fn add_question(&mut self, market_id: &str, base_token_id: u64) -> Result<(u64, u64)> {
        let market = self
            .markets
            .get_mut(market_id)
            .ok_or_else(|| ClobError::MarketNotFound(market_id.to_string()))?;

        let (yes_id, no_id) = market.add_question(base_token_id);
        Ok((yes_id.0, no_id.0))
    }

    /// Get question count for a market
    pub fn question_count(&self, market_id: &str) -> Result<usize> {
        let market = self
            .markets
            .get(market_id)
            .ok_or_else(|| ClobError::MarketNotFound(market_id.to_string()))?;
        Ok(market.question_count())
    }

    /// Submit an order to the multi-outcome market
    pub fn submit_order(
        &mut self,
        market_id: &str,
        maker: String,
        token_id: TokenId,
        side: Side,
        price: Decimal,
        size: Decimal,
        fee_rate_bps: u32,
    ) -> Result<MultiMatchResult> {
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

    fn match_order(&mut self, market_id: &str, mut taker_order: Order) -> Result<MultiMatchResult> {
        let mut result = MultiMatchResult::new(taker_order.id);

        // Phase 1: Match within same question (COMPLEMENTARY)
        self.match_same_question(market_id, &mut taker_order, &mut result)?;

        // Phase 2: Match with same-side complement (MINT/MERGE)
        if taker_order.remaining > Decimal::ZERO {
            self.match_complement_question(market_id, &mut taker_order, &mut result)?;
        }

        // Phase 3: Add remaining to book
        if taker_order.remaining > Decimal::ZERO && taker_order.is_active() {
            let market = self.markets.get_mut(market_id).unwrap();
            let question = market.get_question_for_token_mut(taker_order.token_id).unwrap();
            let book = question.book_mut(taker_order.token_id).unwrap();
            let order_clone = taker_order.clone();
            book.add_order(taker_order);
            self.orders
                .insert(order_clone.id, (market_id.to_string(), order_clone));
            result.resting = true;
        }

        Ok(result)
    }

    /// Match against opposing orders in the same question
    fn match_same_question(
        &mut self,
        market_id: &str,
        taker_order: &mut Order,
        result: &mut MultiMatchResult,
    ) -> Result<()> {
        loop {
            if taker_order.remaining.is_zero() {
                break;
            }

            let match_info = {
                let market = self.markets.get_mut(market_id).unwrap();
                let question = match market.get_question_for_token_mut(taker_order.token_id) {
                    Some(q) => q,
                    None => break,
                };
                let book = match question.book_mut(taker_order.token_id) {
                    Some(b) => b,
                    None => break,
                };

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

                let size = taker_order.remaining.min(maker_order.remaining);
                let price = maker_order.price;
                let taker_fee = calculate_fee(taker_order.fee_rate_bps, price, size);
                let maker_fee = calculate_fee(maker_order.fee_rate_bps, price, size);
                let maker_id = maker_order.id;
                let maker_token_id = maker_order.token_id;

                maker_order.fill(size);
                let maker_filled = !maker_order.is_active();
                level.update_total();

                if maker_filled {
                    level.pop_front();
                }

                Some((maker_id, maker_token_id, price, size, taker_fee, maker_fee, maker_filled))
            };

            let (maker_id, maker_token_id, price, size, taker_fee, maker_fee, maker_filled) =
                match match_info {
                    Some(info) => info,
                    None => break,
                };

            taker_order.fill(size);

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

            if maker_filled {
                let market = self.markets.get_mut(market_id).unwrap();
                let question = market.get_question_for_token_mut(maker_token_id).unwrap();
                let book = question.book_mut(maker_token_id).unwrap();
                book.remove_from_index(maker_id);
                self.orders.remove(&maker_id);

                match taker_order.side {
                    Side::Buy => book.remove_empty_best_ask(),
                    Side::Sell => book.remove_empty_best_bid(),
                }
            }
        }

        Ok(())
    }

    /// Match with same-side orders on complement token (MINT/MERGE within question)
    fn match_complement_question(
        &mut self,
        market_id: &str,
        taker_order: &mut Order,
        result: &mut MultiMatchResult,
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
                let complement_token = match market.complement(taker_order.token_id) {
                    Some(t) => t,
                    None => break,
                };
                let question = match market.get_question_for_token_mut(complement_token) {
                    Some(q) => q,
                    None => break,
                };
                let complement_book = match question.book_mut(complement_token) {
                    Some(b) => b,
                    None => break,
                };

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

                Some((maker_id, complement_token, price, size, taker_fee, maker_fee, maker_filled))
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
                let question = market.get_question_for_token_mut(complement_token).unwrap();
                let complement_book = question.book_mut(complement_token).unwrap();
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

        for question in &mut market.questions {
            if let Some(mut order) = question.yes_book.remove_order(order_id) {
                order.status = OrderStatus::Cancelled;
                return Ok(order);
            }
            if let Some(mut order) = question.no_book.remove_order(order_id) {
                order.status = OrderStatus::Cancelled;
                return Ok(order);
            }
        }

        Err(ClobError::OrderNotFound(order_id))
    }

    /// Get orderbook for a specific token
    pub fn get_orderbook(
        &self,
        market_id: &str,
        token_id: TokenId,
    ) -> Result<(Vec<(Decimal, Decimal)>, Vec<(Decimal, Decimal)>)> {
        let market = self
            .markets
            .get(market_id)
            .ok_or_else(|| ClobError::MarketNotFound(market_id.to_string()))?;

        let question = market
            .get_question_for_token(token_id)
            .ok_or(ClobError::TokenNotInMarket(token_id.0))?;

        let book = if token_id == question.yes_token_id {
            &question.yes_book
        } else {
            &question.no_book
        };

        Ok((book.bids_snapshot(), book.asks_snapshot()))
    }

    /// Determine the market winner
    pub fn determine(&mut self, market_id: &str, winning_index: u8) -> Result<()> {
        let market = self
            .markets
            .get_mut(market_id)
            .ok_or_else(|| ClobError::MarketNotFound(market_id.to_string()))?;

        market
            .determine(winning_index)
            .map_err(|e| ClobError::InvalidPrice(e))
    }

    /// Get market info
    pub fn get_market(&self, market_id: &str) -> Option<&MultiOutcomeMarket> {
        self.markets.get(market_id)
    }
}

impl Default for MultiOutcomeEngine {
    fn default() -> Self {
        Self::new()
    }
}
