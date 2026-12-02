//! Request-level paging decisions keyed by portable transcript identities.
use super::*;
use crate::{conversation::SystemHint, prompts::catalog::PromptCatalog};
use std::collections::BTreeSet;

/// Applies previous selections and budgets the protected prefix, schemas and paging notice.
#[uniffi::export]
pub fn page_request(input: RequestPageInput) -> Result<RequestPage, ContextPagingError> {
    input.validate()?;
    let mut state = PageIdentities::from(input.state);
    let notice = PagingNotice::new();
    let request = RequestHistory {
        messages: &input.messages,
        identities: &input.identities,
        notice: &notice,
        policy: input.policy,
        tool_tokens: input.tool_tokens,
    };

    let visible = request.visible_messages(&state);
    let (prefix, history) = request.split_history(&visible);
    let selection = request.select_history(prefix, history, &state)?;

    let retained = request.apply_selection(history, &selection, &mut state);
    let output = request.outgoing_messages(prefix, retained, &state);

    Ok(RequestPage {
        messages: output,
        state: state.into(),
        changed: selection.changed,
        estimated_tokens: selection.estimated_tokens,
    })
}

impl RequestPageInput {
    fn validate(&self) -> Result<(), ContextPagingError> {
        if self.messages.len() != self.identities.len() {
            return Err(ContextPagingError::InvalidInput);
        }
        if self.tool_tokens < 0 {
            return Err(ContextPagingError::InvalidInput);
        }
        if self
            .messages
            .iter()
            .any(|message| message.additional_input_tokens < 0)
        {
            return Err(ContextPagingError::InvalidInput);
        }
        if self.identities.iter().collect::<BTreeSet<_>>().len() != self.identities.len() {
            return Err(ContextPagingError::InvalidInput);
        }
        Ok(())
    }
}

struct RequestHistory<'a> {
    messages: &'a [ContextMessage],
    identities: &'a [String],
    notice: &'a PagingNotice,
    policy: ContextPagingPolicy,
    tool_tokens: i64,
}

impl RequestHistory<'_> {
    fn visible_messages(&self, state: &PageIdentities) -> Vec<usize> {
        (0..self.messages.len())
            .filter(|index| !state.excluded.contains(&self.identities[*index]))
            .collect()
    }

    fn split_history<'a>(&self, visible: &'a [usize]) -> (&'a [usize], &'a [usize]) {
        let first_user = visible
            .iter()
            .position(|index| self.messages[*index].role == "user")
            .unwrap_or(visible.len());
        visible.split_at(first_user)
    }

    fn select_history(
        &self,
        prefix: &[usize],
        history: &[usize],
        state: &PageIdentities,
    ) -> Result<ContextPagingResult, ContextPagingError> {
        let fixed_tokens = self.fixed_tokens(prefix, state.has_paged);
        if fixed_tokens > self.policy.maximum_tokens {
            return Err(ContextPagingError::ProtectedContentTooLarge);
        }

        page_context(ContextPagingInput {
            messages: self.budgeted_history(history, state),
            previous: self.previous_selection(history, state),
            policy: self.policy.clone(),
            fixed_input_tokens: fixed_tokens,
            protected_ranges: vec![],
        })
    }

    fn fixed_tokens(&self, prefix: &[usize], has_paged: bool) -> i64 {
        self.prefix_tokens(prefix, self.tool_tokens)
            .saturating_add(self.notice.reserved_tokens(has_paged))
    }

    fn outgoing_messages(
        &self,
        prefix: &[usize],
        retained: &[usize],
        state: &PageIdentities,
    ) -> Vec<RequestPageMessage> {
        let mut output: Vec<_> = prefix
            .iter()
            .map(|index| self.output_message(*index, false, state))
            .collect();
        output.extend(
            retained
                .iter()
                .map(|index| self.output_message(*index, true, state)),
        );
        output
    }

    fn latest_user<'a>(&'a self, indices: &[usize]) -> Option<&'a String> {
        indices
            .iter()
            .rev()
            .find(|index| self.messages[**index].role == "user")
            .map(|index| &self.identities[*index])
    }

    fn prefix_tokens(&self, prefix: &[usize], tool_tokens: i64) -> i64 {
        prefix.iter().fold(tool_tokens, |total, index| {
            total.saturating_add(super::estimate::message_cost(&self.messages[*index]))
        })
    }

    fn previous_selection(
        &self,
        history: &[usize],
        state: &PageIdentities,
    ) -> ContextPageSelection {
        ContextPageSelection {
            retained_start: 0,
            masked_result_indices: history
                .iter()
                .enumerate()
                .filter(|(_, index)| state.masked.contains(&self.identities[**index]))
                .map(|(index, _)| index as u64)
                .collect(),
        }
    }

    fn budgeted_history(&self, history: &[usize], state: &PageIdentities) -> Vec<ContextMessage> {
        let mut hinted = state.hinted.clone();
        if state.has_paged
            && let Some(id) = self.latest_user(history)
        {
            hinted.insert(id.clone());
        }
        history
            .iter()
            .map(|index| {
                let mut message = self.messages[*index].clone();
                if message.role == "user" && hinted.contains(&self.identities[*index]) {
                    message.content = self.notice.append_to(&message.content);
                }
                message
            })
            .collect()
    }

    fn apply_selection<'a>(
        &self,
        history: &'a [usize],
        result: &ContextPagingResult,
        state: &mut PageIdentities,
    ) -> &'a [usize] {
        let (excluded, retained) = history.split_at(result.selection.retained_start as usize);
        state
            .excluded
            .extend(excluded.iter().map(|index| self.identities[*index].clone()));
        state.masked.extend(
            result
                .selection
                .masked_result_indices
                .iter()
                .map(|index| self.identities[history[*index as usize]].clone()),
        );
        state.masked.retain(|id| !state.excluded.contains(id));
        state.has_paged |= result.changed;
        if state.has_paged
            && let Some(id) = self.latest_user(retained)
        {
            state.hinted.insert(id.clone());
        }
        state.hinted.retain(|id| !state.excluded.contains(id));
        retained
    }

    fn output_message(
        &self,
        index: usize,
        pageable: bool,
        state: &PageIdentities,
    ) -> RequestPageMessage {
        let message = &self.messages[index];
        let masked = pageable && state.masked.contains(&self.identities[index]);
        let content = if masked {
            Some(OMITTED_TOOL_RESULT.into())
        } else if message.role == "user" && state.hinted.contains(&self.identities[index]) {
            self.notice.append_to(&message.content)
        } else {
            message.content.clone()
        };
        RequestPageMessage {
            index: index as u64,
            content,
            masked,
        }
    }
}

struct PagingNotice {
    text: String,
    tokens: i64,
}

impl PagingNotice {
    fn new() -> Self {
        let notice = PromptCatalog::default_catalog()
            .render("hints/chat/context_paged.jinja".into(), Default::default())
            .expect("embedded paging notice");
        Self {
            tokens: estimate_text(notice.clone()) + 12,
            text: SystemHint::new(vec![notice]).render(),
        }
    }

    fn reserved_tokens(&self, has_paged: bool) -> i64 {
        if has_paged { 0 } else { self.tokens }
    }

    fn append_to(&self, content: &Option<String>) -> Option<String> {
        Some(match content.as_deref() {
            None | Some("") => self.text.clone(),
            Some(body) => format!("{body}\n\n{}", self.text),
        })
    }
}

struct PageIdentities {
    excluded: BTreeSet<String>,
    masked: BTreeSet<String>,
    hinted: BTreeSet<String>,
    has_paged: bool,
}

impl From<RequestPageState> for PageIdentities {
    fn from(state: RequestPageState) -> Self {
        Self {
            excluded: state.excluded.into_iter().collect(),
            masked: state.masked.into_iter().collect(),
            hinted: state.hinted.into_iter().collect(),
            has_paged: state.has_paged,
        }
    }
}

impl From<PageIdentities> for RequestPageState {
    fn from(state: PageIdentities) -> Self {
        Self {
            excluded: state.excluded.into_iter().collect(),
            masked: state.masked.into_iter().collect(),
            hinted: state.hinted.into_iter().collect(),
            has_paged: state.has_paged,
        }
    }
}
