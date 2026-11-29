use crate::system_hints::{host::Host, text::TextProcessing, *};

pub(in crate::system_hints) async fn compose(
    turn: &SystemHintTurn,
    host: &Host,
    text: &TextProcessing,
) -> Result<Option<String>, SystemHintError> {
    let Some(skills) = &turn.agent.skills else {
        return Ok(None);
    };
    let contents = turn
        .conversation
        .messages
        .iter()
        .map(|m| m.content.clone())
        .collect::<Vec<_>>();
    let Some(query) = prepare_hint_skill_query(skills, &contents, turn.runtime.profile) else {
        return Ok(None);
    };
    let has_context = query.has_context;
    let result = match host
        .read(
            &turn.conversation.scope,
            SystemHintDataRequest::SkillSearch { query },
        )
        .await
    {
        Ok(SystemHintDataResult::Skills { result }) => result,
        Err(SystemHintError::Cancelled) => return Err(SystemHintError::Cancelled),
        _ => HintSkillSearchResult::Unavailable,
    };
    Ok(available_skills_hint(
        skills,
        &result,
        has_context,
        turn.runtime.profile,
        text,
    )?)
}
