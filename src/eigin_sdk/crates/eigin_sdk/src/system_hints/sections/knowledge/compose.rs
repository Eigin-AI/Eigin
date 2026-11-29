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
    let substantive = user_text.is_some_and(substantive_knowledge_query);
    if !turn.sources.knowledge
        || user_text.is_none_or(str::is_empty)
        || (!substantive && !state.has_retained_context())
    {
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
                let query = crate::system_hints::text::trim(user_text.unwrap()).to_owned();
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
                hydrate_hint_knowledge(user_text.unwrap(), &snapshot, vector, turn.runtime.now)
            } else {
                vec![]
            };
            Ok(KnowledgeHint {
                body: state.render(user_text, &snapshot, fresh, turn.runtime.profile)?,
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
