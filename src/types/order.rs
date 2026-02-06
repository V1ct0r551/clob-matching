use rust_decimal::Decimal;
use std::time::{SystemTime, UNIX_EPOCH};

/// Unique order identifier
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct OrderId(pub u64);

/// Token identifier
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TokenId(pub u64);

/// Order side
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Buy,
    Sell,
}

/// Order status
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderStatus {
    Open,
    PartiallyFilled,
    Filled,
    Cancelled,
}

/// Core order structure
#[derive(Debug, Clone)]
pub struct Order {
    pub id: OrderId,
    pub maker: String,
    pub token_id: TokenId,
    pub side: Side,
    pub price: Decimal,
    pub size: Decimal,
    pub remaining: Decimal,
    pub fee_rate_bps: u32,
    pub expiration: u64,
    pub created_at: u64,
    pub status: OrderStatus,
}

impl Order {
    pub fn new(
        id: OrderId,
        maker: String,
        token_id: TokenId,
        side: Side,
        price: Decimal,
        size: Decimal,
        fee_rate_bps: u32,
        expiration: u64,
    ) -> Self {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();

        Self {
            id,
            maker,
            token_id,
            side,
            price,
            size,
            remaining: size,
            fee_rate_bps,
            expiration,
            created_at: now,
            status: OrderStatus::Open,
        }
    }

    /// Check if order is expired
    pub fn is_expired(&self) -> bool {
        if self.expiration == 0 {
            return false;
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        now > self.expiration
    }

    /// Check if order can still be filled
    pub fn is_active(&self) -> bool {
        !self.is_expired()
            && self.status != OrderStatus::Filled
            && self.status != OrderStatus::Cancelled
            && self.remaining > Decimal::ZERO
    }

    /// Fill some amount of this order
    pub fn fill(&mut self, amount: Decimal) {
        self.remaining -= amount;
        if self.remaining.is_zero() {
            self.status = OrderStatus::Filled;
        } else {
            self.status = OrderStatus::PartiallyFilled;
        }
    }
}
