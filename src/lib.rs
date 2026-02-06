pub mod error;
pub mod matching;
pub mod orderbook;
pub mod types;

use rust_decimal::Decimal;

pub use error::{ClobError, Result};
pub use matching::{MatchResult, MatchingEngine, MultiMatchResult, MultiOutcomeEngine, OrderBookSnapshot};
pub use orderbook::MultiOutcomeMarket;
pub use types::{Fill, MatchType, Order, OrderId, OrderStatus, Side, TokenId, Trade};

/// High-level Exchange API
pub struct Exchange {
    engine: MatchingEngine,
}

impl Exchange {
    pub fn new() -> Self {
        Self {
            engine: MatchingEngine::new(),
        }
    }

    /// Create a new binary outcome market
    pub fn create_market(&mut self, market_id: &str, yes_token_id: u64, no_token_id: u64) {
        self.engine.register_market(
            market_id.to_string(),
            TokenId(yes_token_id),
            TokenId(no_token_id),
        );
    }

    /// Place a limit order
    ///
    /// # Arguments
    /// * `market_id` - Market identifier
    /// * `maker` - Order maker identifier
    /// * `token_id` - Token to trade (YES or NO)
    /// * `side` - BUY or SELL
    /// * `price` - Price per token (0.0 to 1.0)
    /// * `size` - Number of tokens
    /// * `fee_rate_bps` - Fee rate in basis points
    pub fn place_limit_order(
        &mut self,
        market_id: &str,
        maker: &str,
        token_id: u64,
        side: Side,
        price: Decimal,
        size: Decimal,
        fee_rate_bps: u32,
    ) -> Result<MatchResult> {
        self.engine.submit_order(
            market_id,
            maker.to_string(),
            TokenId(token_id),
            side,
            price,
            size,
            fee_rate_bps,
        )
    }

    /// Cancel an order
    pub fn cancel_order(&mut self, order_id: u64) -> Result<Order> {
        self.engine.cancel_order(OrderId(order_id))
    }

    /// Get order book snapshot
    pub fn get_orderbook(&self, market_id: &str, token_id: u64) -> Result<OrderBookSnapshot> {
        self.engine.get_orderbook(market_id, TokenId(token_id))
    }

    /// Get best bid price
    pub fn get_best_bid(&self, market_id: &str, token_id: u64) -> Result<Option<Decimal>> {
        let book = self.get_orderbook(market_id, token_id)?;
        Ok(book.bids.first().map(|(p, _)| *p))
    }

    /// Get best ask price
    pub fn get_best_ask(&self, market_id: &str, token_id: u64) -> Result<Option<Decimal>> {
        let book = self.get_orderbook(market_id, token_id)?;
        Ok(book.asks.first().map(|(p, _)| *p))
    }

    /// Get order by ID
    pub fn get_order(&self, order_id: u64) -> Option<&Order> {
        self.engine.get_order(OrderId(order_id))
    }
}

impl Default for Exchange {
    fn default() -> Self {
        Self::new()
    }
}

/// High-level Multi-Outcome Exchange API (NegRisk style)
pub struct MultiExchange {
    engine: MultiOutcomeEngine,
}

impl MultiExchange {
    pub fn new() -> Self {
        Self {
            engine: MultiOutcomeEngine::new(),
        }
    }

    /// Create a new multi-outcome market
    pub fn create_market(&mut self, market_id: &str) {
        self.engine.create_market(market_id);
    }

    /// Add a question (outcome) to the market
    /// Returns (yes_token_id, no_token_id)
    pub fn add_question(&mut self, market_id: &str, base_token_id: u64) -> Result<(u64, u64)> {
        self.engine.add_question(market_id, base_token_id)
    }

    /// Get question count
    pub fn question_count(&self, market_id: &str) -> Result<usize> {
        self.engine.question_count(market_id)
    }

    /// Place a limit order
    pub fn place_limit_order(
        &mut self,
        market_id: &str,
        maker: &str,
        token_id: u64,
        side: Side,
        price: Decimal,
        size: Decimal,
        fee_rate_bps: u32,
    ) -> Result<MultiMatchResult> {
        self.engine.submit_order(
            market_id,
            maker.to_string(),
            TokenId(token_id),
            side,
            price,
            size,
            fee_rate_bps,
        )
    }

    /// Cancel an order
    pub fn cancel_order(&mut self, order_id: u64) -> Result<Order> {
        self.engine.cancel_order(OrderId(order_id))
    }

    /// Get orderbook for a token
    pub fn get_orderbook(
        &self,
        market_id: &str,
        token_id: u64,
    ) -> Result<(Vec<(Decimal, Decimal)>, Vec<(Decimal, Decimal)>)> {
        self.engine.get_orderbook(market_id, TokenId(token_id))
    }

    /// Determine the winner
    pub fn determine(&mut self, market_id: &str, winning_index: u8) -> Result<()> {
        self.engine.determine(market_id, winning_index)
    }

    /// Get market info
    pub fn get_market(&self, market_id: &str) -> Option<&MultiOutcomeMarket> {
        self.engine.get_market(market_id)
    }
}

impl Default for MultiExchange {
    fn default() -> Self {
        Self::new()
    }
}
