use crate::knowledge::{AuthorizedKnowledgeSnapshot, KnowledgeSource, KnowledgeWorkspace};
use std::sync::Arc;

pub(super) fn snapshot(
    scope: String,
    intent: &str,
    findings: Vec<(String, i64, String, String)>,
) -> AuthorizedKnowledgeSnapshot {
    let fields = [
        ("intent_ids", "list"),
        ("observed_at", "string"),
        ("sources", "list"),
        ("content", "string"),
    ]
    .map(|(name, kind)| format!("field {{ name = \"{name}\" type = \"{kind}\" required = false }}"))
    .join("\n");
    let mut sources = vec![KnowledgeSource {
        id: "schema".into(),
        path: "schema.firm".into(),
        read_only: true,
        content: format!("schema preparation {{ {fields} }}"),
    }];
    let quote = |text: &str| serde_json::to_string(text).unwrap();
    for (id, observed, source, content) in findings {
        let at = chrono::DateTime::from_timestamp(observed, 0)
            .unwrap()
            .to_rfc3339();
        sources.push(KnowledgeSource {
            id: id.clone(), path: format!("{id}.firm"), read_only: false,
            content: format!("preparation {id} {{ intent_ids = [{}] observed_at = {} sources = [{}] content = {} }}", quote(intent), quote(&at), quote(&source), quote(&content)),
        });
    }
    AuthorizedKnowledgeSnapshot {
        workspace: Arc::new(KnowledgeWorkspace::new(sources).unwrap()),
        metadata: vec![],
        scope,
        access_revision: "captured".into(),
    }
}
