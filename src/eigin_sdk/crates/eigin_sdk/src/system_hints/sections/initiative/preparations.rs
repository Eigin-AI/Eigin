use crate::knowledge::{AuthorizedKnowledgeSnapshot, KnowledgeFieldValue};

/// Typed presentation extracted from an unexpired preparation entity.
pub(super) struct PreparationFinding {
    pub id: String,
    pub intent_ids: Vec<String>,
    pub observed_at: Option<f64>,
    pub observed_display: Option<String>,
    pub sources_display: Option<String>,
    pub content_display: Option<String>,
}

pub(super) fn iso_timestamp(seconds: f64) -> Option<String> {
    if !seconds.is_finite() {
        return None;
    }
    chrono::DateTime::from_timestamp(seconds.floor() as i64, 0)
        .map(|date| date.to_rfc3339_opts(chrono::SecondsFormat::Secs, true))
}

pub(super) fn preparation_findings(
    snapshot: Option<&AuthorizedKnowledgeSnapshot>,
) -> Vec<PreparationFinding> {
    let Some(snapshot) = snapshot else {
        return vec![];
    };
    snapshot
        .workspace
        .list_entities("preparation".into())
        .into_iter()
        .filter_map(|id| {
            if snapshot
                .metadata
                .iter()
                .any(|entry| entry.qualified_id.eq_ignore_ascii_case(&id) && entry.memory.expired)
            {
                return None;
            }
            let entity = snapshot.workspace.get_entity(
                "preparation".into(),
                id.strip_prefix("preparation.").unwrap_or(&id).into(),
            )?;
            let field = |name: &str| {
                entity
                    .fields
                    .iter()
                    .find(|field| field.name == name)
                    .map(|field| &field.value)
            };
            let strings = |value: Option<&KnowledgeFieldValue>| match value {
                Some(KnowledgeFieldValue::List { items: values }) => values
                    .iter()
                    .filter_map(|value| {
                        if let KnowledgeFieldValue::String { value } = value {
                            Some(value.clone())
                        } else {
                            None
                        }
                    })
                    .collect::<Vec<_>>(),
                Some(KnowledgeFieldValue::String { value }) => vec![value.clone()],
                _ => vec![],
            };
            let observed_at = match field("observed_at") {
                Some(
                    KnowledgeFieldValue::DateTime { value } | KnowledgeFieldValue::String { value },
                ) => chrono::DateTime::parse_from_rfc3339(value)
                    .ok()
                    .map(|date| date.timestamp() as f64),
                _ => None,
            };
            let sources = strings(field("sources"));
            let content_display = match field("content") {
                Some(KnowledgeFieldValue::String { value }) => Some(value.clone()),
                _ => None,
            };
            Some(PreparationFinding {
                id: entity.id.clone(),
                intent_ids: strings(field("intent_ids")),
                observed_at,
                observed_display: observed_at.and_then(iso_timestamp),
                sources_display: (!sources.is_empty()).then(|| sources.join(", ")),
                content_display,
            })
        })
        .collect()
}
