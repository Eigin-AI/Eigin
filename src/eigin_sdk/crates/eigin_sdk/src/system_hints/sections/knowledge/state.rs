use std::collections::{HashMap, HashSet};

use crate::knowledge::AuthorizedKnowledgeSnapshot;
use crate::prompts::catalog::PromptCatalogError;
use crate::system_hints::sections::knowledge::{
    HintKnowledgeEntry, build_entry, canonical, qualified_id,
};
use crate::system_hints::{SystemHintProfile, render, text};

struct RetainedEntry {
    entry: HintKnowledgeEntry,
    stale_turns: u8,
}

/// Session-local knowledge retention, isolated by the host's access-scope identity.
#[derive(Default)]
pub struct KnowledgeHintState {
    scope: Option<String>,
    access_revision: Option<String>,
    retained: HashMap<String, RetainedEntry>,
}

impl KnowledgeHintState {
    pub(in crate::system_hints) fn has_retained_context(&self) -> bool {
        !self.retained.is_empty()
    }

    /// Removes retained data when knowledge is disconnected or authorization fails.
    pub fn clear(&mut self) {
        self.scope = None;
        self.access_revision = None;
        self.retained.clear();
    }

    /// Ages retained entries during a transient failure without exposing unverified data.
    pub fn age_unavailable(&mut self) {
        self.retained.retain(|_, retained| {
            retained.stale_turns += 1;
            retained.stale_turns <= 2
        });
    }

    /// Revalidates retained content against the current authorized snapshot.
    /// Empty user text does not age entries; fresh matches reset their stale counter.
    pub fn render(
        &mut self,
        user_text: Option<&str>,
        snapshot: &AuthorizedKnowledgeSnapshot,
        fresh: Vec<HintKnowledgeEntry>,
        profile: SystemHintProfile,
    ) -> Result<Option<String>, PromptCatalogError> {
        if self.scope.as_deref() != Some(&snapshot.scope) {
            self.retained.clear();
            self.scope = Some(snapshot.scope.clone());
        }
        let access_changed = self.access_revision.as_deref() != Some(&snapshot.access_revision);
        self.access_revision = Some(snapshot.access_revision.clone());
        let expired: HashSet<_> = snapshot
            .metadata
            .iter()
            .filter(|entry| entry.memory.expired)
            .map(|entry| canonical(&entry.qualified_id))
            .collect();
        self.retained.retain(|id, retained| {
            if expired.contains(id) {
                return false;
            }
            let Some(entity) = snapshot.workspace.get_entity(
                retained.entry.entity_type.clone(),
                retained
                    .entry
                    .qualified_id
                    .strip_prefix(&format!("{}.", retained.entry.entity_type))
                    .unwrap_or(&retained.entry.qualified_id)
                    .to_owned(),
            ) else {
                return false;
            };
            if access_changed {
                retained.entry =
                    build_entry(&entity, retained.entry.score, &snapshot.workspace, &expired);
            }
            true
        });
        if user_text.is_none_or(str::is_empty) {
            return Ok(None);
        }
        let mut fresh_ids = HashSet::new();
        for entry in fresh {
            let id = canonical(&entry.qualified_id);
            if expired.contains(&id) {
                continue;
            }
            let Some(entity) = snapshot.workspace.get_entity(
                entry.entity_type.clone(),
                entry
                    .qualified_id
                    .strip_prefix(&format!("{}.", entry.entity_type))
                    .unwrap_or(&entry.qualified_id)
                    .to_owned(),
            ) else {
                continue;
            };
            if canonical(&qualified_id(&entity)) != id {
                continue;
            }
            fresh_ids.insert(id.clone());
            self.retained.insert(
                id,
                RetainedEntry {
                    entry: build_entry(&entity, entry.score, &snapshot.workspace, &expired),
                    stale_turns: 0,
                },
            );
        }
        self.retained.retain(|id, retained| {
            if !fresh_ids.contains(id) {
                retained.stale_turns += 1;
            }
            retained.stale_turns <= 2
        });
        let mut selected: Vec<_> = self.retained.values().collect();
        selected.sort_by(|a, b| {
            a.stale_turns
                .cmp(&b.stale_turns)
                .then_with(|| b.entry.score.total_cmp(&a.entry.score))
                .then_with(|| a.entry.qualified_id.cmp(&b.entry.qualified_id))
        });
        selected.truncate(3);
        if selected.is_empty() {
            return Ok(None);
        }
        if profile == SystemHintProfile::Small {
            return Ok(Some(
                selected
                    .iter()
                    .map(|retained| format!("- {}", text::truncate(&retained.entry.summary, 60)))
                    .collect::<Vec<_>>()
                    .join("\n"),
            ));
        }
        let mut lines = vec![];
        for retained in selected {
            let entry = &retained.entry;
            lines.push(format!("- **{}** — {}", entry.qualified_id, entry.summary));
            if !entry.relationships.is_empty() {
                let mut line = format!("  - Related: {}", entry.relationships.join(", "));
                if entry.more_relationships > 0 {
                    line.push_str(&format!(" (+{} more)", entry.more_relationships));
                }
                lines.push(line);
            }
        }
        render("relevant_knowledge", &[("entries", &lines.join("\n"))]).map(Some)
    }
}
