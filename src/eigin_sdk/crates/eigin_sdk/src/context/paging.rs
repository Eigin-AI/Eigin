use super::ContextMessage;
use super::estimate::{message_cost, message_cost_with_content};
use crate::conversation::{ASSISTANT_ROLE, TOOL_ROLE, USER_ROLE};
use std::collections::BTreeSet;

/// Replacement for an omitted tool-result body.
pub const OMITTED_TOOL_RESULT: &str = "[omitted]";

/// Input-local range which must remain intact and unmasked.
#[derive(Clone, Debug, uniffi::Record)]
pub struct ContextProtectedRange {
    /// Inclusive message index.
    pub start: u64,
    /// Exclusive message index.
    pub end: u64,
}

/// Explicit previous selection; indices refer to the supplied history.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ContextPageSelection {
    /// First retained message. Must be a user-turn boundary or zero.
    pub retained_start: u64,
    /// Tool-result bodies already omitted, in ascending order.
    pub masked_result_indices: Vec<u64>,
}

/// Caller-selected budgets, including fixed input overhead.
#[derive(Clone, Debug, uniffi::Record)]
pub struct ContextPagingPolicy {
    /// Reduce when estimated input exceeds this value.
    pub trigger_tokens: i64,
    /// Desired input size after reduction.
    pub target_tokens: i64,
    /// Absolute safe input limit after output reservation.
    pub maximum_tokens: i64,
    /// Completed turns to preserve in addition to the current turn when they fit the hard limit.
    pub minimum_recent_turns: u64,
}

/// Pure paging inputs. System instructions and schemas belong in fixed_input_tokens.
#[derive(Clone, Debug, uniffi::Record)]
pub struct ContextPagingInput {
    /// Conversation history, starting at a user turn; no system messages.
    pub messages: Vec<ContextMessage>,
    /// Previously applied selection, rebased by the host to these messages.
    pub previous: ContextPageSelection,
    /// Trigger, target, and hard input limits.
    pub policy: ContextPagingPolicy,
    /// Cost of system instructions, schemas, and other nonpageable input.
    pub fixed_input_tokens: i64,
    /// Provider-required active groups; the newest user turn is always protected.
    pub protected_ranges: Vec<ContextProtectedRange>,
}

/// Instructions for the host to apply to a copy of its original messages.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ContextPagingResult {
    /// Retained suffix and omitted tool bodies.
    pub selection: ContextPageSelection,
    /// Estimated input cost after selection, including fixed overhead.
    pub estimated_tokens: i64,
    /// Whether this call changed the selection.
    pub changed: bool,
}

/// Invalid inputs or protected content that cannot fit the request.
#[derive(Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum ContextPagingError {
    /// Budgets, message roles, or selection ranges are inconsistent.
    #[error("Invalid context paging input")]
    InvalidInput,
    /// Even the smallest valid selection exceeds the safe input limit.
    #[error("Protected context exceeds the safe input budget")]
    ProtectedContentTooLarge,
}

/// Selects older tool-result masks, then whole-turn eviction, without mutable state.
/// The host must supply valid tool pairing and protect provider-required groups.
#[uniffi::export]
pub fn page_context(input: ContextPagingInput) -> Result<ContextPagingResult, ContextPagingError> {
    let mut page = ContextPage::new(&input)?;
    let policy = &input.policy;
    if page.tokens > policy.trigger_tokens as u128 {
        let recent_start = page.recent_start(policy.minimum_recent_turns);
        page.reduce_to(policy.target_tokens as u128, recent_start);
        if page.tokens > policy.maximum_tokens as u128 {
            page.reduce_to(policy.maximum_tokens as u128, page.newest());
        }
    }
    page.finish()
}

struct ContextPage<'a> {
    input: &'a ContextPagingInput,
    start: usize,
    masks: BTreeSet<u64>,
    turns: Vec<usize>,
    costs: Vec<u128>,
    tokens: u128,
}

impl<'a> ContextPage<'a> {
    fn new(input: &'a ContextPagingInput) -> Result<Self, ContextPagingError> {
        let start = validate(input)?;
        let turns = input.messages[start..]
            .iter()
            .enumerate()
            .filter_map(|(offset, message)| (message.role == USER_ROLE).then_some(start + offset))
            .collect();
        let masks: BTreeSet<_> = input
            .previous
            .masked_result_indices
            .iter()
            .copied()
            .collect();
        // Wide totals permit exact subtraction even when individual estimates saturate.
        let costs: Vec<_> = input
            .messages
            .iter()
            .enumerate()
            .map(|(i, message)| {
                if masks.contains(&(i as u64)) {
                    masked_cost(message) as u128
                } else {
                    message_cost(message) as u128
                }
            })
            .collect();
        let tokens = input.fixed_input_tokens as u128 + costs[start..].iter().sum::<u128>();
        Ok(Self {
            input,
            start,
            masks,
            turns,
            costs,
            tokens,
        })
    }

    fn newest(&self) -> usize {
        self.turns
            .last()
            .copied()
            .unwrap_or(self.input.messages.len())
    }

    fn recent_start(&self, minimum_recent_turns: u64) -> usize {
        let recent_count = usize::try_from(minimum_recent_turns).unwrap_or(usize::MAX);
        let index = self
            .turns
            .len()
            .saturating_sub(1)
            .saturating_sub(recent_count);
        self.turns
            .get(index)
            .copied()
            .unwrap_or_else(|| self.newest())
    }

    fn reduce_to(&mut self, goal: u128, boundary: usize) {
        self.mask_results(goal, boundary);
        self.evict_turns(goal, boundary);
    }

    fn mask_results(&mut self, goal: u128, boundary: usize) {
        for i in self.start..boundary {
            if self.tokens <= goal {
                break;
            }
            let message = &self.input.messages[i];
            if self.masks.contains(&(i as u64)) || !can_mask(self.input, self.newest(), i, message)
            {
                continue;
            }
            let replacement = masked_cost(message) as u128;
            if replacement < self.costs[i] {
                self.masks.insert(i as u64);
                self.tokens -= self.costs[i] - replacement;
                self.costs[i] = replacement;
            }
        }
    }

    fn evict_turns(&mut self, goal: u128, boundary: usize) {
        for &next in &self.turns {
            if self.tokens <= goal || next > boundary {
                break;
            }
            if next <= self.start {
                continue;
            }
            if (self.start..next).any(|i| is_protected(self.input, self.newest(), i)) {
                break;
            }
            self.tokens -= self.costs[self.start..next].iter().sum::<u128>();
            self.start = next;
        }
    }

    fn finish(mut self) -> Result<ContextPagingResult, ContextPagingError> {
        if self.tokens > self.input.policy.maximum_tokens as u128 {
            return Err(ContextPagingError::ProtectedContentTooLarge);
        }
        self.masks.retain(|i| *i >= self.start as u64);
        let selection = ContextPageSelection {
            retained_start: self.start as u64,
            masked_result_indices: self.masks.into_iter().collect(),
        };
        Ok(ContextPagingResult {
            changed: selection != self.input.previous,
            selection,
            estimated_tokens: self.tokens as i64,
        })
    }
}

fn masked_cost(message: &ContextMessage) -> i64 {
    message_cost_with_content(message, OMITTED_TOOL_RESULT)
}

fn is_protected(input: &ContextPagingInput, newest: usize, index: usize) -> bool {
    index >= newest
        || input
            .protected_ranges
            .iter()
            .any(|r| (r.start..r.end).contains(&(index as u64)))
}

fn can_mask(
    input: &ContextPagingInput,
    newest: usize,
    index: usize,
    message: &ContextMessage,
) -> bool {
    message.role == TOOL_ROLE
        && !message.has_reasoning_history
        && !is_protected(input, newest, index)
}

fn validate(input: &ContextPagingInput) -> Result<usize, ContextPagingError> {
    let start = usize::try_from(input.previous.retained_start)
        .map_err(|_| ContextPagingError::InvalidInput)?;
    let messages = &input.messages;
    if !valid_budget(input) || !valid_start(messages, start) {
        return Err(ContextPagingError::InvalidInput);
    }
    if !messages.iter().all(valid_message) || !valid_protected_ranges(input, start) {
        return Err(ContextPagingError::InvalidInput);
    }
    if !valid_previous_masks(input, start) {
        return Err(ContextPagingError::InvalidInput);
    }
    Ok(start)
}

fn valid_budget(input: &ContextPagingInput) -> bool {
    let policy = &input.policy;
    policy.target_tokens > 0
        && policy.target_tokens < policy.trigger_tokens
        && policy.trigger_tokens <= policy.maximum_tokens
        && input.fixed_input_tokens >= 0
}

fn valid_start(messages: &[ContextMessage], start: usize) -> bool {
    if messages.is_empty() {
        return start == 0;
    }
    messages
        .get(start)
        .is_some_and(|message| message.role == USER_ROLE)
}

fn valid_message(message: &ContextMessage) -> bool {
    matches!(
        message.role.as_str(),
        USER_ROLE | ASSISTANT_ROLE | TOOL_ROLE
    ) && message.additional_input_tokens >= 0
}

fn valid_protected_ranges(input: &ContextPagingInput, start: usize) -> bool {
    input.protected_ranges.iter().all(|range| {
        range.start < range.end
            && range.end <= input.messages.len() as u64
            && range.start >= start as u64
    })
}

fn valid_previous_masks(input: &ContextPagingInput, start: usize) -> bool {
    let masks = &input.previous.masked_result_indices;
    let newest = input
        .messages
        .iter()
        .rposition(|message| message.role == USER_ROLE)
        .unwrap_or(input.messages.len());
    masks.windows(2).all(|pair| pair[0] < pair[1])
        && masks.iter().all(|&index| {
            if !(start as u64..input.messages.len() as u64).contains(&index) {
                return false;
            }
            let index = index as usize;
            can_mask(input, newest, index, &input.messages[index])
        })
}
