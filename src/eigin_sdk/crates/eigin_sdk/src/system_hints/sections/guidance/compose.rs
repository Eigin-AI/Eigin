use crate::system_hints::{host::Host, *};

pub(in crate::system_hints) async fn compose(
    turn: &SystemHintTurn,
    host: &Host,
) -> Result<Option<String>, SystemHintError> {
    let Some(context) = &turn.agent.guidance else {
        return Ok(None);
    };
    if turn.runtime.profile == SystemHintProfile::Small
        || !context.bootstrap_complete
        || !turn
            .conversation
            .messages
            .iter()
            .any(|message| message.role == HintMessageRole::Assistant)
    {
        return Ok(None);
    }
    let mut context = context.clone();
    context.capabilities.retain(|feature| match feature {
        GuidanceCapability::Knowledge => turn.sources.knowledge,
        GuidanceCapability::Initiatives => turn.sources.initiatives,
        GuidanceCapability::Configuration => turn.agent.skills.is_some(),
        _ => true,
    });
    if context.capabilities.is_empty() {
        return Ok(None);
    }
    for _ in 0..3 {
        let history = match host
            .read(
                &turn.conversation.scope,
                SystemHintDataRequest::GuidanceHistory,
            )
            .await
        {
            Ok(SystemHintDataResult::GuidanceHistory {
                entries: Some(entries),
            }) => entries,
            Err(SystemHintError::Cancelled) => return Err(SystemHintError::Cancelled),
            _ => return Ok(None),
        };
        let Some(delivery) = select_guidance(
            &context,
            &turn.conversation.messages,
            Some(&history),
            turn.runtime.now,
            turn.runtime.profile,
        )?
        else {
            return Ok(None);
        };
        let expected = history
            .iter()
            .find(|e| e.id == delivery.history_entry.id)
            .cloned();
        match host
            .perform(
                &turn.conversation.scope,
                SystemHintEffect::RecordGuidance {
                    expected,
                    delivery: delivery.history_entry,
                },
            )
            .await
        {
            Ok(SystemHintEffectResult::GuidanceRecorded { accepted: true }) => {
                return Ok(Some(delivery.body));
            }
            Err(SystemHintError::Cancelled) => return Err(SystemHintError::Cancelled),
            Ok(SystemHintEffectResult::GuidanceRecorded { accepted: false }) => continue,
            _ => return Ok(None),
        }
    }
    Ok(None)
}
