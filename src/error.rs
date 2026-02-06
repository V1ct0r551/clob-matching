use thiserror::Error;

use crate::types::order::OrderId;

#[derive(Error, Debug)]
pub enum ClobError {
    #[error("Market '{0}' not found")]
    MarketNotFound(String),

    #[error("Order {0:?} not found")]
    OrderNotFound(OrderId),

    #[error("Invalid price: {0}")]
    InvalidPrice(String),

    #[error("Invalid size: must be positive")]
    InvalidSize,

    #[error("Token {0} not found in market")]
    TokenNotInMarket(u64),
}

pub type Result<T> = std::result::Result<T, ClobError>;
