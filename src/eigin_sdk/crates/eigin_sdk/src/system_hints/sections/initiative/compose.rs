use crate::system_hints::{host::Host, *};

#[derive(Default)]
pub(in crate::system_hints) struct InitiativeHint {
    pub body: Option<String>,
    pub validation: Option<InitiativeValidation>,
}

pub(in crate::system_hints) struct InitiativeValidation {
    revision: String,
    fallback: Option<String>,
}

pub(in crate::system_hints) async fn compose(
    turn: &SystemHintTurn,
    host: &Host,
) -> Result<InitiativeHint, SystemHintError> {
    if !turn.sources.initiatives || turn.conversation.chat_id.is_none() {
        return Ok(InitiativeHint::default());
    }
    match host
        .read(&turn.conversation.scope, SystemHintDataRequest::Initiative)
        .await
    {
        Ok(SystemHintDataResult::Initiative {
            snapshot: Some(mut initiative),
        }) => {
            initiative.preparations = initiative
                .preparations
                .take()
                .filter(|snapshot| snapshot.scope == turn.conversation.scope.key());
            let revision = initiative
                .preparations
                .as_ref()
                .map(|snapshot| snapshot.access_revision.clone());
            let body = render(&initiative, turn)?;
            let validation = if let Some(revision) = revision {
                initiative.preparations = None;
                Some(InitiativeValidation {
                    revision,
                    fallback: render(&initiative, turn)?,
                })
            } else {
                None
            };
            Ok(InitiativeHint { body, validation })
        }
        Err(SystemHintError::Cancelled) => Err(SystemHintError::Cancelled),
        _ => Ok(InitiativeHint::default()),
    }
}

pub(in crate::system_hints) async fn validate(
    validation: InitiativeValidation,
    scope: &HintScope,
    host: &Host,
    sections: &mut Vec<(SystemHintSection, String)>,
) -> Result<(), SystemHintError> {
    match host
        .read(
            scope,
            SystemHintDataRequest::ValidateKnowledge {
                access_revision: validation.revision,
            },
        )
        .await
    {
        Ok(SystemHintDataResult::KnowledgeValidated { valid: true }) => {}
        Err(SystemHintError::Cancelled) => return Err(SystemHintError::Cancelled),
        _ => {
            if let Some(fallback) = validation.fallback {
                for (section, body) in sections {
                    if *section == SystemHintSection::Initiative {
                        *body = fallback.clone();
                    }
                }
            } else {
                sections.retain(|(section, _)| *section != SystemHintSection::Initiative);
            }
        }
    }
    Ok(())
}

fn render(
    initiative: &HintInitiative,
    turn: &SystemHintTurn,
) -> Result<Option<String>, SystemHintError> {
    Ok(initiative_hint(
        initiative,
        &turn.conversation.scope.agent_id,
        &turn.conversation.scope.space_id,
        turn.conversation.chat_id.as_deref(),
        turn.conversation
            .messages
            .iter()
            .any(|m| m.role == HintMessageRole::User),
        turn.runtime.now,
        turn.runtime.profile,
    )?)
}
