use crate::types::order::TokenId;

use super::book::OrderBook;

/// Binary outcome market (YES/NO)
#[derive(Debug)]
pub struct Market {
    pub id: String,
    pub yes_token_id: TokenId,
    pub no_token_id: TokenId,
    pub yes_book: OrderBook,
    pub no_book: OrderBook,
}

impl Market {
    pub fn new(id: String, yes_token_id: TokenId, no_token_id: TokenId) -> Self {
        Self {
            id,
            yes_token_id,
            no_token_id,
            yes_book: OrderBook::new(yes_token_id),
            no_book: OrderBook::new(no_token_id),
        }
    }

    /// Get complement token ID
    pub fn complement(&self, token_id: TokenId) -> Option<TokenId> {
        if token_id == self.yes_token_id {
            Some(self.no_token_id)
        } else if token_id == self.no_token_id {
            Some(self.yes_token_id)
        } else {
            None
        }
    }

    /// Check if token belongs to this market
    pub fn contains_token(&self, token_id: TokenId) -> bool {
        token_id == self.yes_token_id || token_id == self.no_token_id
    }

    /// Get book for token
    pub fn book_mut(&mut self, token_id: TokenId) -> Option<&mut OrderBook> {
        if token_id == self.yes_token_id {
            Some(&mut self.yes_book)
        } else if token_id == self.no_token_id {
            Some(&mut self.no_book)
        } else {
            None
        }
    }

    /// Get complement book
    pub fn complement_book_mut(&mut self, token_id: TokenId) -> Option<&mut OrderBook> {
        if token_id == self.yes_token_id {
            Some(&mut self.no_book)
        } else if token_id == self.no_token_id {
            Some(&mut self.yes_book)
        } else {
            None
        }
    }
}
