use rust_decimal::Decimal;
use std::collections::VecDeque;

use crate::types::order::{Order, OrderId};

/// A price level containing orders at the same price (FIFO)
#[derive(Debug, Clone)]
pub struct PriceLevel {
    pub price: Decimal,
    pub orders: VecDeque<Order>,
    pub total_quantity: Decimal,
}

impl PriceLevel {
    pub fn new(price: Decimal) -> Self {
        Self {
            price,
            orders: VecDeque::new(),
            total_quantity: Decimal::ZERO,
        }
    }

    pub fn add_order(&mut self, order: Order) {
        self.total_quantity += order.remaining;
        self.orders.push_back(order);
    }

    pub fn remove_order(&mut self, order_id: OrderId) -> Option<Order> {
        if let Some(pos) = self.orders.iter().position(|o| o.id == order_id) {
            let order = self.orders.remove(pos)?;
            self.total_quantity -= order.remaining;
            Some(order)
        } else {
            None
        }
    }

    /// Get immutable reference to front order
    pub fn front(&self) -> Option<&Order> {
        self.orders.front()
    }

    /// Get mutable reference to front order
    pub fn front_mut(&mut self) -> Option<&mut Order> {
        self.orders.front_mut()
    }

    /// Remove and return front order
    pub fn pop_front(&mut self) -> Option<Order> {
        if let Some(order) = self.orders.pop_front() {
            self.total_quantity -= order.remaining;
            Some(order)
        } else {
            None
        }
    }

    /// Update total after modifying an order
    pub fn update_total(&mut self) {
        self.total_quantity = self.orders.iter().map(|o| o.remaining).sum();
    }

    pub fn is_empty(&self) -> bool {
        self.orders.is_empty()
    }

    pub fn len(&self) -> usize {
        self.orders.len()
    }
}
