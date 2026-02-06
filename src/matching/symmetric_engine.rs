//! Symmetric Matching Engine
//!
//! ## 对称性分析
//!
//! 在二元市场中，YES 和 NO 是**独立交易**的 Token，不能直接互换。
//! 对称性通过以下机制保证：
//!
//! ### 1. MINT 操作保证买方对称性
//! ```text
//! BUY YES @ 0.60 + BUY NO @ 0.50 → MINT
//! 条件: price_YES + price_NO >= 1.0
//! ```
//! 这意味着：如果市场认为 YES 值 0.60，NO 值 0.50（总和 1.10 > 1），
//! 可以铸造新 Token 满足两个买家。
//!
//! ### 2. MERGE 操作保证卖方对称性
//! ```text
//! SELL YES @ 0.40 + SELL NO @ 0.50 → MERGE
//! 条件: price_YES + price_NO <= 1.0
//! ```
//! 这意味着：如果卖家愿意以总价 0.90 < 1.0 出售 YES+NO，
//! 可以合并成 USDC 满足两个卖家。
//!
//! ### 3. 价格自然收敛
//! 套利者会确保: P(YES) + P(NO) ≈ 1.0
//! - 如果 P(YES) + P(NO) > 1: 卖双边赚取差价
//! - 如果 P(YES) + P(NO) < 1: 买双边赚取差价
//!
//! ### 不存在 "SYNTHETIC" 撮合
//! BUY YES 不能直接与 SELL NO 撮合，因为它们是不同的 Token！

use rust_decimal::Decimal;
use rust_decimal_macros::dec;
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::error::{ClobError, Result};
use crate::orderbook::Market;
use crate::types::order::{Order, OrderId, OrderStatus, Side, TokenId};
use crate::types::trade::{Fill, MatchType, Trade};

const ONE: Decimal = dec!(1);

/// 撮合结果
#[derive(Debug, Clone)]
pub struct SymmetricMatchResult {
    pub taker_order_id: OrderId,
    pub trades: Vec<Trade>,
    pub fills: Vec<Fill>,
    pub resting: bool,
}

impl SymmetricMatchResult {
    pub fn new(taker_order_id: OrderId) -> Self {
        Self {
            taker_order_id,
            trades: Vec::new(),
            fills: Vec::new(),
            resting: false,
        }
    }
}

/// 对称撮合引擎
///
/// 撮合顺序（以 BUY YES @ 0.60 为例）：
/// 1. COMPLEMENTARY: YES 订单簿的 SELL 单 @ <= 0.60
/// 2. MINT: NO 订单簿的 BUY 单 @ >= 0.40 (使得 0.60 + NO_price >= 1.0)
pub struct SymmetricEngine {
    markets: HashMap<String, Market>,
    orders: HashMap<OrderId, (String, Order)>,
    next_order_id: u64,
    next_trade_id: u64,
}

impl SymmetricEngine {
    pub fn new() -> Self {
        Self {
            markets: HashMap::new(),
            orders: HashMap::new(),
            next_order_id: 1,
            next_trade_id: 1,
        }
    }

    pub fn register_market(&mut self, id: String, yes_token_id: TokenId, no_token_id: TokenId) {
        let market = Market::new(id.clone(), yes_token_id, no_token_id);
        self.markets.insert(id, market);
    }

    pub fn submit_order(
        &mut self,
        market_id: &str,
        maker: String,
        token_id: TokenId,
        side: Side,
        price: Decimal,
        size: Decimal,
        fee_rate_bps: u32,
    ) -> Result<SymmetricMatchResult> {
        if price <= Decimal::ZERO || price >= ONE {
            return Err(ClobError::InvalidPrice(format!(
                "Price must be in (0, 1), got {}",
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
            order_id, maker, token_id, side, price, size, fee_rate_bps, 0,
        );

        self.match_order(market_id, order)
    }

    fn match_order(
        &mut self,
        market_id: &str,
        mut taker_order: Order,
    ) -> Result<SymmetricMatchResult> {
        let mut result = SymmetricMatchResult::new(taker_order.id);

        // Phase 1: COMPLEMENTARY
        self.match_complementary(market_id, &mut taker_order, &mut result)?;

        // Phase 2: MINT/MERGE
        if taker_order.remaining > Decimal::ZERO {
            self.match_mint_merge(market_id, &mut taker_order, &mut result)?;
        }

        // Rest on book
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

    fn match_complementary(
        &mut self,
        market_id: &str,
        taker_order: &mut Order,
        result: &mut SymmetricMatchResult,
    ) -> Result<()> {
        loop {
            if taker_order.remaining.is_zero() {
                break;
            }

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

                let maker = match level.front_mut() {
                    Some(o) => o,
                    None => break,
                };

                let crosses = match taker_order.side {
                    Side::Buy => taker_order.price >= maker.price,
                    Side::Sell => maker.price >= taker_order.price,
                };

                if !crosses {
                    break;
                }

                let size = taker_order.remaining.min(maker.remaining);
                let price = maker.price;
                let maker_id = maker.id;
                let maker_token = maker.token_id;

                maker.fill(size);
                let maker_filled = !maker.is_active();
                level.update_total();

                if maker_filled {
                    level.pop_front();
                }

                Some((maker_id, maker_token, price, size, maker_filled))
            };

            let (maker_id, maker_token, price, size, maker_filled) = match match_info {
                Some(info) => info,
                None => break,
            };

            taker_order.fill(size);

            let trade = self.create_trade(
                taker_order.id,
                maker_id,
                maker_token,
                MatchType::Complementary,
                price,
                size,
                taker_order.side,
            );
            result.trades.push(trade);
            result.fills.push(Fill {
                order_id: maker_id,
                fill_amount: size,
                fill_price: price,
                fee: Decimal::ZERO,
            });

            if maker_filled {
                let market = self.markets.get_mut(market_id).unwrap();
                let book = market.book_mut(maker_token).unwrap();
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

    fn match_mint_merge(
        &mut self,
        market_id: &str,
        taker_order: &mut Order,
        result: &mut SymmetricMatchResult,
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

                let maker = match level.front_mut() {
                    Some(o) => o,
                    None => break,
                };

                let crosses = match taker_order.side {
                    Side::Buy => taker_order.price + maker.price >= ONE,
                    Side::Sell => taker_order.price + maker.price <= ONE,
                };

                if !crosses {
                    break;
                }

                let size = taker_order.remaining.min(maker.remaining);
                let price = (taker_order.price + maker.price) / dec!(2);
                let maker_id = maker.id;

                maker.fill(size);
                let maker_filled = !maker.is_active();
                level.update_total();

                if maker_filled {
                    level.pop_front();
                }

                Some((maker_id, complement_token, price, size, maker_filled))
            };

            let (maker_id, complement_token, price, size, maker_filled) = match match_info {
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
            );
            result.trades.push(trade);
            result.fills.push(Fill {
                order_id: maker_id,
                fill_amount: size,
                fill_price: price,
                fee: Decimal::ZERO,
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
            taker_fee: Decimal::ZERO,
            maker_fee: Decimal::ZERO,
            timestamp,
        }
    }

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

    pub fn get_orderbook(
        &self,
        market_id: &str,
        token_id: TokenId,
    ) -> Result<(Vec<(Decimal, Decimal)>, Vec<(Decimal, Decimal)>)> {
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

        Ok((book.bids_snapshot(), book.asks_snapshot()))
    }
}

impl Default for SymmetricEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试 MINT 撮合保证买方对称性
    ///
    /// 场景：Alice 想买 YES，Bob 想买 NO
    /// 如果他们的出价之和 >= 1，可以 MINT 新 Token
    #[test]
    fn test_mint_symmetry() {
        let mut engine = SymmetricEngine::new();
        engine.register_market("TEST".to_string(), TokenId(1), TokenId(2));

        // Alice: BUY YES @ 0.60
        let alice = engine
            .submit_order("TEST", "alice".to_string(), TokenId(1), Side::Buy, dec!(0.60), dec!(100), 0)
            .unwrap();
        assert!(alice.resting);

        // Bob: BUY NO @ 0.50
        // 0.60 + 0.50 = 1.10 >= 1.0, 可以 MINT
        let bob = engine
            .submit_order("TEST", "bob".to_string(), TokenId(2), Side::Buy, dec!(0.50), dec!(100), 0)
            .unwrap();

        assert_eq!(bob.trades.len(), 1);
        assert_eq!(bob.trades[0].match_type, MatchType::Mint);
        assert_eq!(bob.trades[0].size, dec!(100));
        // 执行价格 = (0.60 + 0.50) / 2 = 0.55
        assert_eq!(bob.trades[0].price, dec!(0.55));
    }

    /// 测试 MERGE 撮合保证卖方对称性
    ///
    /// 场景：Alice 想卖 YES，Bob 想卖 NO
    /// 如果他们的要价之和 <= 1，可以 MERGE 换回 USDC
    #[test]
    fn test_merge_symmetry() {
        let mut engine = SymmetricEngine::new();
        engine.register_market("TEST".to_string(), TokenId(1), TokenId(2));

        // Alice: SELL YES @ 0.40
        let alice = engine
            .submit_order("TEST", "alice".to_string(), TokenId(1), Side::Sell, dec!(0.40), dec!(100), 0)
            .unwrap();
        assert!(alice.resting);

        // Bob: SELL NO @ 0.50
        // 0.40 + 0.50 = 0.90 <= 1.0, 可以 MERGE
        let bob = engine
            .submit_order("TEST", "bob".to_string(), TokenId(2), Side::Sell, dec!(0.50), dec!(100), 0)
            .unwrap();

        assert_eq!(bob.trades.len(), 1);
        assert_eq!(bob.trades[0].match_type, MatchType::Merge);
        assert_eq!(bob.trades[0].size, dec!(100));
        // 执行价格 = (0.40 + 0.50) / 2 = 0.45
        assert_eq!(bob.trades[0].price, dec!(0.45));
    }

    /// 测试 MERGE 自动触发
    ///
    /// 当两个卖单的价格之和 <= 1 时，会自动 MERGE
    /// 这体现了系统的对称性：卖家不需要等待买家
    #[test]
    fn test_auto_merge() {
        let mut engine = SymmetricEngine::new();
        engine.register_market("TEST".to_string(), TokenId(1), TokenId(2));

        // MM1: SELL YES @ 0.55
        let mm1 = engine
            .submit_order("TEST", "mm1".to_string(), TokenId(1), Side::Sell, dec!(0.55), dec!(100), 0)
            .unwrap();
        assert!(mm1.resting, "MM1 should rest initially");

        // MM2: SELL NO @ 0.40
        // 0.55 + 0.40 = 0.95 <= 1.0，满足 MERGE 条件
        // 两个卖家可以合并 Token 换回 USDC！
        let mm2 = engine
            .submit_order("TEST", "mm2".to_string(), TokenId(2), Side::Sell, dec!(0.40), dec!(100), 0)
            .unwrap();

        // 应该自动 MERGE
        assert_eq!(mm2.trades.len(), 1, "Should auto-merge");
        assert_eq!(mm2.trades[0].match_type, MatchType::Merge);
        assert_eq!(mm2.trades[0].size, dec!(100));
        // 执行价格 = (0.55 + 0.40) / 2 = 0.475
        assert_eq!(mm2.trades[0].price, dec!(0.475));

        // 订单簿应该为空
        let (_, yes_asks) = engine.get_orderbook("TEST", TokenId(1)).unwrap();
        let (_, no_asks) = engine.get_orderbook("TEST", TokenId(2)).unwrap();
        assert!(yes_asks.is_empty(), "YES asks should be empty after MERGE");
        assert!(no_asks.is_empty(), "NO asks should be empty after MERGE");
    }

    /// 测试做市商订单不会自动MERGE（价格和 > 1）
    #[test]
    fn test_no_auto_merge_when_profitable() {
        let mut engine = SymmetricEngine::new();
        engine.register_market("TEST".to_string(), TokenId(1), TokenId(2));

        // 做市商报价：SELL YES @ 0.55, SELL NO @ 0.50
        // 0.55 + 0.50 = 1.05 > 1.0，不能 MERGE
        // 这是做市商的正常利润空间
        let mm1 = engine
            .submit_order("TEST", "mm1".to_string(), TokenId(1), Side::Sell, dec!(0.55), dec!(100), 0)
            .unwrap();
        assert!(mm1.resting);

        let mm2 = engine
            .submit_order("TEST", "mm2".to_string(), TokenId(2), Side::Sell, dec!(0.50), dec!(100), 0)
            .unwrap();
        assert!(mm2.resting, "MM2 should rest because 0.55 + 0.50 > 1");
        assert!(mm2.trades.is_empty());

        // 两个订单都应该在订单簿上
        let (_, yes_asks) = engine.get_orderbook("TEST", TokenId(1)).unwrap();
        let (_, no_asks) = engine.get_orderbook("TEST", TokenId(2)).unwrap();
        assert_eq!(yes_asks.len(), 1);
        assert_eq!(no_asks.len(), 1);
    }

    /// 测试价格边界
    #[test]
    fn test_price_boundaries() {
        let mut engine = SymmetricEngine::new();
        engine.register_market("TEST".to_string(), TokenId(1), TokenId(2));

        // MINT 边界: 0.50 + 0.50 = 1.0, 刚好可以 MINT
        engine
            .submit_order("TEST", "a".to_string(), TokenId(1), Side::Buy, dec!(0.50), dec!(100), 0)
            .unwrap();
        let result = engine
            .submit_order("TEST", "b".to_string(), TokenId(2), Side::Buy, dec!(0.50), dec!(100), 0)
            .unwrap();
        assert_eq!(result.trades.len(), 1);
        assert_eq!(result.trades[0].match_type, MatchType::Mint);
    }

    /// 测试 MINT 不满足条件
    #[test]
    fn test_mint_no_match() {
        let mut engine = SymmetricEngine::new();
        engine.register_market("TEST".to_string(), TokenId(1), TokenId(2));

        // 0.40 + 0.50 = 0.90 < 1.0, 不能 MINT
        engine
            .submit_order("TEST", "a".to_string(), TokenId(1), Side::Buy, dec!(0.40), dec!(100), 0)
            .unwrap();
        let result = engine
            .submit_order("TEST", "b".to_string(), TokenId(2), Side::Buy, dec!(0.50), dec!(100), 0)
            .unwrap();

        assert!(result.trades.is_empty());
        assert!(result.resting);
    }
}
