use crate::knowledge::AuthorizedKnowledgeSnapshot;
use crate::system_hints::{host::Host, *};

#[derive(Default)]
pub(in crate::system_hints) struct KnowledgeHint {
    pub body: Option<String>,
    pub revision: Option<String>,
}

pub(in crate::system_hints) async fn compose(
    turn: &SystemHintTurn,
    user_text: Option<&str>,
    state: &mut KnowledgeHintState,
    host: &Host,
) -> Result<KnowledgeHint, SystemHintError> {
    let Some(user_text) = user_text.filter(|text| !text.is_empty()) else {
        return Ok(KnowledgeHint::default());
    };
    if !turn.sources.knowledge {
        return Ok(KnowledgeHint::default());
    }
    let substantive = substantive_knowledge_query(user_text);
    if !substantive && !state.has_retained_context() {
        return Ok(KnowledgeHint::default());
    }
    match host
        .read(&turn.conversation.scope, SystemHintDataRequest::Knowledge)
        .await
    {
        Ok(SystemHintDataResult::Knowledge {
            snapshot: Some(snapshot),
        }) => {
            if snapshot.scope != turn.conversation.scope.key() {
                state.clear();
                return Err(SystemHintError::AccessChanged);
            }
            let fresh = if substantive {
                hydrate(turn, user_text, &snapshot, host).await?
            } else {
                vec![]
            };
            Ok(KnowledgeHint {
                body: state.render(Some(user_text), &snapshot, fresh, turn.runtime.profile)?,
                revision: Some(snapshot.access_revision),
            })
        }
        Err(SystemHintError::Cancelled) => Err(SystemHintError::Cancelled),
        Ok(SystemHintDataResult::Knowledge { snapshot: None }) => {
            state.clear();
            Ok(KnowledgeHint::default())
        }
        _ => {
            state.age_unavailable();
            Ok(KnowledgeHint::default())
        }
    }
}

async fn hydrate(
    turn: &SystemHintTurn,
    user_text: &str,
    snapshot: &AuthorizedKnowledgeSnapshot,
    host: &Host,
) -> Result<Vec<HintKnowledgeEntry>, SystemHintError> {
    let query = crate::system_hints::text::trim(user_text).to_owned();
    let vector = match host
        .read(
            &turn.conversation.scope,
            SystemHintDataRequest::Embedding { query },
        )
        .await
    {
        Ok(SystemHintDataResult::Embedding { vector }) => vector,
        Err(SystemHintError::Cancelled) => return Err(SystemHintError::Cancelled),
        _ => vec![],
    };
    Ok(hydrate_hint_knowledge(
        user_text,
        snapshot,
        vector,
        turn.runtime.now,
    ))
}

pub(in crate::system_hints) async fn validate(
    access_revision: String,
    scope: &HintScope,
    state: &mut KnowledgeHintState,
    host: &Host,
    sections: &mut Vec<(SystemHintSection, String)>,
) -> Result<(), SystemHintError> {
    match host
        .read(
            scope,
            SystemHintDataRequest::ValidateKnowledge { access_revision },
        )
        .await
    {
        Ok(SystemHintDataResult::KnowledgeValidated { valid: true }) => {}
        Err(SystemHintError::Cancelled) => return Err(SystemHintError::Cancelled),
        result => {
            if matches!(
                result,
                Ok(SystemHintDataResult::KnowledgeValidated { valid: false })
            ) {
                state.clear();
            }
            sections.retain(|(section, _)| *section != SystemHintSection::RelatedKnowledge);
        }
    }
    Ok(())
}
