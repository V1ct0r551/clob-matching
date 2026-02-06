use rust_decimal::Decimal;
use std::collections::{BTreeMap, HashMap};

use super::level::PriceLevel;
use crate::types::order::{Order, OrderId, Side, TokenId};

/// OrderBook for a single token
#[derive(Debug)]
pub struct OrderBook {
    pub token_id: TokenId,
    /// Bids sorted by price descending (best first)
    /// Using negative price as key for descending order
    bids: BTreeMap<i128, PriceLevel>,
    /// Asks sorted by price ascending (best first)
    asks: BTreeMap<i128, PriceLevel>,
    /// Quick lookup: order_id -> (side, price_key)
    order_index: HashMap<OrderId, (Side, i128)>,
}

impl OrderBook {
    pub fn new(token_id: TokenId) -> Self {
        Self {
            token_id,
            bids: BTreeMap::new(),
            asks: BTreeMap::new(),
            order_index: HashMap::new(),
        }
    }

    /// Convert Decimal price to i128 key (scaled by 1e12)
    fn price_to_key(price: Decimal, side: Side) -> i128 {
        // Scale to avoid floating point issues (use 1e12 to avoid overflow)
        use rust_decimal::prelude::ToPrimitive;
        let scale = Decimal::from(1_000_000_000_000i64); // 1e12
        let scaled = (price * scale).to_i128().unwrap_or(0);
        match side {
            Side::Buy => -scaled, // Negative for descending order
            Side::Sell => scaled,
        }
    }

    /// Add an order to the book
    pub fn add_order(&mut self, order: Order) {
        let key = Self::price_to_key(order.price, order.side);
        let price = order.price;
        let side = order.side;
        let order_id = order.id;

        match side {
            Side::Buy => {
                self.bids
                    .entry(key)
                    .or_insert_with(|| PriceLevel::new(price))
                    .add_order(order);
            }
            Side::Sell => {
                self.asks
                    .entry(key)
                    .or_insert_with(|| PriceLevel::new(price))
                    .add_order(order);
            }
        }

        self.order_index.insert(order_id, (side, key));
    }

    /// Remove an order from the book
    pub fn remove_order(&mut self, order_id: OrderId) -> Option<Order> {
        let (side, key) = self.order_index.remove(&order_id)?;

        match side {
            Side::Buy => {
                if let Some(level) = self.bids.get_mut(&key) {
                    let order = level.remove_order(order_id);
                    if level.is_empty() {
                        self.bids.remove(&key);
                    }
                    order
                } else {
                    None
                }
            }
            Side::Sell => {
                if let Some(level) = self.asks.get_mut(&key) {
                    let order = level.remove_order(order_id);
                    if level.is_empty() {
                        self.asks.remove(&key);
                    }
                    order
                } else {
                    None
                }
            }
        }
    }

    /// Get best bid price
    pub fn best_bid(&self) -> Option<Decimal> {
        self.bids.first_key_value().map(|(_, level)| level.price)
    }

    /// Get best ask price
    pub fn best_ask(&self) -> Option<Decimal> {
        self.asks.first_key_value().map(|(_, level)| level.price)
    }

    /// Get best bid level (immutable)
    pub fn best_bid_level(&self) -> Option<&PriceLevel> {
        self.bids.first_key_value().map(|(_, level)| level)
    }

    /// Get best ask level (immutable)
    pub fn best_ask_level(&self) -> Option<&PriceLevel> {
        self.asks.first_key_value().map(|(_, level)| level)
    }

    /// Get best bid level (mutable)
    pub fn best_bid_level_mut(&mut self) -> Option<&mut PriceLevel> {
        self.bids.first_entry().map(|e| e.into_mut())
    }

    /// Get best ask level (mutable)
    pub fn best_ask_level_mut(&mut self) -> Option<&mut PriceLevel> {
        self.asks.first_entry().map(|e| e.into_mut())
    }

    /// Remove empty best bid level
    pub fn remove_empty_best_bid(&mut self) {
        if let Some(entry) = self.bids.first_entry() {
            if entry.get().is_empty() {
                entry.remove();
            }
        }
    }

    /// Remove empty best ask level
    pub fn remove_empty_best_ask(&mut self) {
        if let Some(entry) = self.asks.first_entry() {
            if entry.get().is_empty() {
                entry.remove();
            }
        }
    }

    /// Remove an order from index (after it's been removed from level)
    pub fn remove_from_index(&mut self, order_id: OrderId) {
        self.order_index.remove(&order_id);
    }

    /// Get bids as vec (price, quantity)
    pub fn bids_snapshot(&self) -> Vec<(Decimal, Decimal)> {
        self.bids
            .values()
            .map(|level| (level.price, level.total_quantity))
            .collect()
    }

    /// Get asks as vec (price, quantity)
    pub fn asks_snapshot(&self) -> Vec<(Decimal, Decimal)> {
        self.asks
            .values()
            .map(|level| (level.price, level.total_quantity))
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.bids.is_empty() && self.asks.is_empty()
    }
}
