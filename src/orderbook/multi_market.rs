use rust_decimal::Decimal;
use std::collections::HashMap;

use super::book::OrderBook;
use crate::types::order::TokenId;

/// Represents a single question in a multi-outcome market
#[derive(Debug)]
pub struct Question {
    pub index: u8,
    pub yes_token_id: TokenId,
    pub no_token_id: TokenId,
    pub yes_book: OrderBook,
    pub no_book: OrderBook,
}

impl Question {
    pub fn new(index: u8, yes_token_id: TokenId, no_token_id: TokenId) -> Self {
        Self {
            index,
            yes_token_id,
            no_token_id,
            yes_book: OrderBook::new(yes_token_id),
            no_book: OrderBook::new(no_token_id),
        }
    }

    pub fn complement(&self, token_id: TokenId) -> Option<TokenId> {
        if token_id == self.yes_token_id {
            Some(self.no_token_id)
        } else if token_id == self.no_token_id {
            Some(self.yes_token_id)
        } else {
            None
        }
    }

    pub fn contains_token(&self, token_id: TokenId) -> bool {
        token_id == self.yes_token_id || token_id == self.no_token_id
    }

    pub fn book_mut(&mut self, token_id: TokenId) -> Option<&mut OrderBook> {
        if token_id == self.yes_token_id {
            Some(&mut self.yes_book)
        } else if token_id == self.no_token_id {
            Some(&mut self.no_book)
        } else {
            None
        }
    }
}

/// Multi-outcome market (NegRisk style)
///
/// Example: "Who will win the election?"
/// - Question 0: Alice wins? (YES_A / NO_A)
/// - Question 1: Bob wins? (YES_B / NO_B)
/// - Question 2: Carol wins? (YES_C / NO_C)
///
/// Constraint: Only one question can resolve to YES (mutually exclusive outcomes)
///
/// Key operations:
/// - Buy YES_A = betting Alice wins
/// - Buy NO_A = betting Alice doesn't win
/// - Convert NO_A + NO_B → $1 + YES_C (if only 3 candidates)
#[derive(Debug)]
pub struct MultiOutcomeMarket {
    pub id: String,
    pub questions: Vec<Question>,
    /// Map token_id -> question_index for quick lookup
    token_to_question: HashMap<TokenId, usize>,
    /// Whether the market has been determined
    pub determined: bool,
    /// Which question resolved to YES (if determined)
    pub result_index: Option<u8>,
}

impl MultiOutcomeMarket {
    pub fn new(id: String) -> Self {
        Self {
            id,
            questions: Vec::new(),
            token_to_question: HashMap::new(),
            determined: false,
            result_index: None,
        }
    }

    /// Add a new question to the market
    /// Returns (yes_token_id, no_token_id)
    pub fn add_question(&mut self, base_token_id: u64) -> (TokenId, TokenId) {
        let index = self.questions.len() as u8;
        // Token ID scheme: YES = base + index*2, NO = base + index*2 + 1
        let yes_id = TokenId(base_token_id + (index as u64) * 2);
        let no_id = TokenId(base_token_id + (index as u64) * 2 + 1);

        let question = Question::new(index, yes_id, no_id);
        self.questions.push(question);

        self.token_to_question.insert(yes_id, index as usize);
        self.token_to_question.insert(no_id, index as usize);

        (yes_id, no_id)
    }

    pub fn question_count(&self) -> usize {
        self.questions.len()
    }

    /// Find which question a token belongs to
    pub fn get_question_for_token(&self, token_id: TokenId) -> Option<&Question> {
        self.token_to_question
            .get(&token_id)
            .map(|&idx| &self.questions[idx])
    }

    pub fn get_question_for_token_mut(&mut self, token_id: TokenId) -> Option<&mut Question> {
        if let Some(&idx) = self.token_to_question.get(&token_id) {
            Some(&mut self.questions[idx])
        } else {
            None
        }
    }

    /// Check if token belongs to this market
    pub fn contains_token(&self, token_id: TokenId) -> bool {
        self.token_to_question.contains_key(&token_id)
    }

    /// Get complement token within the same question
    pub fn complement(&self, token_id: TokenId) -> Option<TokenId> {
        self.get_question_for_token(token_id)
            .and_then(|q| q.complement(token_id))
    }

    /// Check if a token is a YES token
    pub fn is_yes_token(&self, token_id: TokenId) -> bool {
        self.get_question_for_token(token_id)
            .map(|q| token_id == q.yes_token_id)
            .unwrap_or(false)
    }

    /// Check if a token is a NO token
    pub fn is_no_token(&self, token_id: TokenId) -> bool {
        self.get_question_for_token(token_id)
            .map(|q| token_id == q.no_token_id)
            .unwrap_or(false)
    }

    /// Get all YES token IDs
    pub fn all_yes_tokens(&self) -> Vec<TokenId> {
        self.questions.iter().map(|q| q.yes_token_id).collect()
    }

    /// Get all NO token IDs
    pub fn all_no_tokens(&self) -> Vec<TokenId> {
        self.questions.iter().map(|q| q.no_token_id).collect()
    }

    /// Calculate theoretical price relationship
    /// In a complete market: sum of all YES prices should equal 1.0
    pub fn implied_yes_prices(&self, no_prices: &[Decimal]) -> Vec<Decimal> {
        if no_prices.len() != self.questions.len() {
            return vec![];
        }

        // For multi-outcome: YES_i = 1 - NO_i (for the individual question)
        // But the sum of all YES prices should = 1
        // This is a simplified approximation
        no_prices.iter().map(|no| Decimal::ONE - *no).collect()
    }

    /// Determine the market (resolve one question as YES)
    pub fn determine(&mut self, winning_index: u8) -> Result<(), String> {
        if self.determined {
            return Err("Market already determined".to_string());
        }
        if winning_index as usize >= self.questions.len() {
            return Err("Invalid question index".to_string());
        }

        self.determined = true;
        self.result_index = Some(winning_index);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_multi_outcome_market_creation() {
        let mut market = MultiOutcomeMarket::new("ELECTION".to_string());

        // Add 4 candidates
        let (yes_a, no_a) = market.add_question(100);
        let (yes_b, no_b) = market.add_question(100);
        let (yes_c, no_c) = market.add_question(100);
        let (yes_d, no_d) = market.add_question(100);

        assert_eq!(market.question_count(), 4);

        // Check token IDs
        assert_eq!(yes_a, TokenId(100));
        assert_eq!(no_a, TokenId(101));
        assert_eq!(yes_b, TokenId(102));
        assert_eq!(no_b, TokenId(103));
        assert_eq!(yes_c, TokenId(104));
        assert_eq!(no_c, TokenId(105));
        assert_eq!(yes_d, TokenId(106));
        assert_eq!(no_d, TokenId(107));

        // Check complement
        assert_eq!(market.complement(yes_a), Some(no_a));
        assert_eq!(market.complement(no_a), Some(yes_a));

        // Check is_yes/is_no
        assert!(market.is_yes_token(yes_a));
        assert!(market.is_no_token(no_a));
    }

    #[test]
    fn test_market_determination() {
        let mut market = MultiOutcomeMarket::new("ELECTION".to_string());
        market.add_question(100);
        market.add_question(100);
        market.add_question(100);

        assert!(!market.determined);

        // Alice wins (question 0)
        market.determine(0).unwrap();

        assert!(market.determined);
        assert_eq!(market.result_index, Some(0));

        // Can't determine twice
        assert!(market.determine(1).is_err());
    }
}
