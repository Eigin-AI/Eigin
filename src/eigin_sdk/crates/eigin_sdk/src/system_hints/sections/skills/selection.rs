use super::types::*;
use std::collections::HashSet;

use crate::prompts::catalog::PromptCatalogError;
use crate::skills::skill_ranking_defaults;
use crate::system_hints::{SystemHintProfile, render, text};

/// Selects recent context and caps language-aware sentence parts before retrieval.
pub fn prepare_hint_skill_query(
    skills: &HintSkills,
    message_contents: &[Option<String>],
    profile: SystemHintProfile,
) -> Option<HintSkillQuery> {
    if profile == SystemHintProfile::Small {
        return None;
    }
    let eligible = activatable_hint_skills(skills);
    if eligible.is_empty() {
        return None;
    }
    let context = message_contents
        .iter()
        .skip(message_contents.len().saturating_sub(3))
        .filter_map(Option::as_deref)
        .collect::<Vec<_>>()
        .join("\n");
    let mut parts: Vec<_> = text::sentences(&context)
        .iter()
        .map(|part| text::trim(part))
        .filter(|part| !part.is_empty())
        .take(4)
        .map(str::to_owned)
        .collect();
    if parts.is_empty() {
        parts.push(context.clone());
    }
    Some(HintSkillQuery {
        parts,
        eligible_ids: eligible.iter().map(|skill| skill.id.clone()).collect(),
        threshold: skill_ranking_defaults().hint_threshold,
        limit: skill_ranking_defaults().hint_limit,
        has_context: !context.is_empty(),
    })
}

/// Returns eligible catalog entries in catalog order.
pub fn activatable_hint_skills(skills: &HintSkills) -> Vec<&HintSkill> {
    skills
        .catalog
        .iter()
        .filter(|skill| {
            if skill.always_active || skills.active_ids.contains(&skill.id) {
                return false;
            }
            let missing: Vec<_> = skill
                .required_capabilities
                .iter()
                .filter(|cap| !skills.connected_capabilities.contains(cap))
                .collect();
            missing.is_empty()
                || !missing
                    .iter()
                    .all(|cap| skills.declined_capabilities.contains(cap))
        })
        .collect()
}

/// Renders active instructions in active-session order, retaining unavailable notes.
pub fn active_skills_hint(skills: &HintSkills, profile: SystemHintProfile) -> Option<String> {
    if profile == SystemHintProfile::Small {
        return None;
    }
    let mut sections: Vec<_> = skills
        .active_ids
        .iter()
        .filter_map(|id| {
            skills
                .catalog
                .iter()
                .find(|skill| &skill.id == id)
                .map(|skill| format!("### {}\n\n{}", skill.name, text::trim(&skill.instruction)))
        })
        .collect();
    sections.extend(skills.unavailable_active.iter().map(|failure| {
        format!(
            "{} is currently unavailable ({}).",
            failure.name, failure.reason
        )
    }));
    (!sections.is_empty()).then(|| sections.join("\n\n"))
}

/// Renders a resolved stage without requiring a platform flow registry.
pub fn active_flow_hint(
    flow: &HintFlow,
    profile: SystemHintProfile,
) -> Result<Option<String>, PromptCatalogError> {
    if profile == SystemHintProfile::Small {
        return Ok(None);
    }
    let Some(stage) = flow.stages.get(flow.stage as usize) else {
        return Ok(None);
    };
    let instructions = if stage.show_notes && !flow.notes.is_empty() {
        let notes = flow
            .notes
            .iter()
            .map(|note| format!("- {note}"))
            .collect::<Vec<_>>()
            .join("\n");
        crate::system_hints::rendering::render_raw(
            "flow/notes",
            &[("instructions", &stage.instructions), ("notes", &notes)],
        )?
    } else {
        stage.instructions.clone()
    };
    crate::system_hints::rendering::render_raw(
        "flow/active",
        &[
            ("name", &flow.name),
            ("stage", &(flow.stage + 1).to_string()),
            ("count", &flow.stages.len().to_string()),
            ("stage_name", &stage.name),
            ("instructions", &instructions),
        ],
    )
    .map(Some)
}

/// Applies retrieval fallback and renders eligible skills; never trusts returned IDs.
pub(in crate::system_hints) fn available_skills_hint(
    skills: &HintSkills,
    search: &HintSkillSearchResult,
    has_query_context: bool,
    profile: SystemHintProfile,
    presentation: &text::TextProcessing,
) -> Result<Option<String>, PromptCatalogError> {
    if profile == SystemHintProfile::Small {
        return Ok(None);
    }
    let eligible = activatable_hint_skills(skills);
    if eligible.is_empty() {
        return Ok(None);
    }
    let (selected, remaining) = match search {
        HintSkillSearchResult::Unavailable => (
            eligible.iter().take(20).copied().collect::<Vec<_>>(),
            eligible.len().saturating_sub(20),
        ),
        HintSkillSearchResult::Matches { skill_ids } => {
            if !has_query_context {
                return Ok(None);
            }
            let mut seen = HashSet::new();
            (
                skill_ids
                    .iter()
                    .filter(|id| seen.insert(*id))
                    .filter_map(|id| eligible.iter().find(|skill| skill.id == *id).copied())
                    .take(skill_ranking_defaults().hint_limit as usize)
                    .collect(),
                0,
            )
        }
    };
    if selected.is_empty() {
        return Ok(None);
    }
    let mut lines: Vec<_> = selected
        .into_iter()
        .map(|skill| {
            let base = format!(
                "- {} (`{}`): {}",
                skill.name,
                skill.id,
                text::truncate(&skill.summary, 160)
            );
            let needed = if let Some(preset) = &skill.connection_preset_name {
                Some(preset.clone())
            } else {
                let groups: Vec<_> = skills
                    .capability_providers
                    .iter()
                    .filter(|group| {
                        skill.required_capabilities.contains(&group.capability)
                            && !skills.connected_capabilities.contains(&group.capability)
                    })
                    .map(|group| group.provider_names.join(" or "))
                    .collect();
                let names = presentation.join_list(&groups);
                (!names.is_empty()).then_some(names)
            };
            match needed {
                Some(needed) => render(
                    "skills/connection",
                    &[("skill", &base), ("providers", &needed)],
                ),
                None => Ok(base),
            }
        })
        .collect::<Result<_, _>>()?;
    if remaining > 0 {
        lines.push(render(
            "skills/overflow",
            &[("count", &remaining.to_string())],
        )?);
    }
    render("available_skills", &[("skills", &lines.join("\n"))]).map(Some)
}
