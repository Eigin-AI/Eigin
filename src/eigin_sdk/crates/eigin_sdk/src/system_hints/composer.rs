use super::host::Host;
use super::sections::{
    guidance::compose as guidance, initiative::compose as initiative,
    knowledge::compose as knowledge, skills::compose as skills,
};
use super::text::TextProcessing;
use super::*;
use crate::conversation::SystemHint;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};

/// Default section ordering for hosts adopting Eigin's current hint policy.
#[uniffi::export]
pub fn system_hint_default_sections(profile: SystemHintProfile) -> Vec<SystemHintSection> {
    SystemHintConfiguration::default()
        .sections(profile)
        .to_vec()
}

#[derive(Default)]
struct HintSectionState {
    mode: InteractionHintState,
    knowledge: KnowledgeHintState,
}

#[derive(Default)]
struct ComposerState {
    scope: Option<HintScope>,
    sections: HintSectionState,
}

/// Configured built-in sections and their session-local state.
#[derive(uniffi::Object)]
pub struct SystemHintComposer {
    config: SystemHintConfiguration,
    state: Mutex<Option<ComposerState>>,
}

#[uniffi::export]
impl SystemHintComposer {
    /// Rejects repeated section IDs within either profile.
    #[uniffi::constructor]
    pub fn new(
        full: Vec<SystemHintSection>,
        small: Vec<SystemHintSection>,
    ) -> Result<Arc<Self>, SystemHintError> {
        let config = SystemHintConfiguration::new(full, small).map_err(|e| {
            SystemHintError::Configuration {
                message: e.to_string(),
            }
        })?;
        Ok(Arc::new(Self {
            config,
            state: Mutex::new(Some(ComposerState::default())),
        }))
    }
}

/// Cancellable, single-use composition. Independent composers can run concurrently.
#[derive(uniffi::Object)]
pub struct SystemHintOperation {
    composer: Arc<SystemHintComposer>,
    turn: Mutex<Option<SystemHintTurn>>,
    host: Arc<Host>,
    started: AtomicBool,
}

#[uniffi::export]
impl SystemHintOperation {
    #[uniffi::constructor]
    pub fn new(
        composer: Arc<SystemHintComposer>,
        turn: SystemHintTurn,
        host: Box<dyn SystemHintHost>,
    ) -> Arc<Self> {
        Arc::new(Self {
            composer,
            turn: Mutex::new(Some(turn)),
            host: Host::new(host),
            started: AtomicBool::new(false),
        })
    }

    /// Acquires the session lease and releases it even when this future is dropped.
    pub async fn run(&self) -> Result<Option<Arc<SystemHint>>, SystemHintError> {
        self.finish_with(true, |hint| hint).await
    }

    /// Stops outstanding host work and rejects late callback completions.
    pub fn cancel(&self) {
        self.host.close();
    }
}

impl SystemHintOperation {
    /// Commits session state only after the complete request-local result is built.
    pub(crate) async fn finish_with<T>(
        &self,
        skill_discovery: bool,
        finish: impl FnOnce(Option<Arc<SystemHint>>) -> T,
    ) -> Result<T, SystemHintError> {
        if self.started.swap(true, Ordering::AcqRel) {
            return Err(SystemHintError::AlreadyStarted);
        }
        let _close = HostCloseGuard(self.host.clone());
        self.host.check()?;
        let state = self
            .composer
            .state
            .lock()
            .unwrap()
            .take()
            .ok_or(SystemHintError::Busy)?;
        let mut lease = ComposerLease {
            composer: &self.composer,
            state: Some(state),
        };
        let turn = self
            .turn
            .lock()
            .unwrap()
            .take()
            .ok_or(SystemHintError::AlreadyStarted)?;
        let text = TextProcessing::new(&turn.runtime.locale)?;
        let previous = lease.state.as_mut().unwrap();
        // Retry with the old interaction mode, but never restore unvalidated knowledge on failure.
        let mut state = ComposerState {
            scope: previous.scope.clone(),
            sections: HintSectionState {
                mode: previous.sections.mode.clone(),
                knowledge: std::mem::take(&mut previous.sections.knowledge),
            },
        };
        if state.scope.as_ref() != Some(&turn.conversation.scope) {
            state = ComposerState {
                scope: Some(turn.conversation.scope.clone()),
                ..Default::default()
            };
        }
        if !turn.sources.knowledge {
            state.sections.knowledge.clear();
        }
        let sections: Vec<_> = self
            .composer
            .config
            .sections(turn.runtime.profile)
            .iter()
            .copied()
            .filter(|section| skill_discovery || *section != SystemHintSection::AvailableSkills)
            .collect();
        let hint = compose(&turn, &sections, &mut state.sections, &self.host, &text).await?;
        self.host.check()?;
        let result = finish(hint);
        self.host.check()?;
        lease.state = Some(state);
        Ok(result)
    }
}

impl Drop for SystemHintOperation {
    fn drop(&mut self) {
        self.cancel();
    }
}

struct HostCloseGuard(Arc<Host>);

impl Drop for HostCloseGuard {
    fn drop(&mut self) {
        self.0.close();
    }
}

struct ComposerLease<'a> {
    composer: &'a SystemHintComposer,
    state: Option<ComposerState>,
}

impl Drop for ComposerLease<'_> {
    fn drop(&mut self) {
        *self.composer.state.lock().unwrap() = self.state.take();
    }
}

async fn compose(
    turn: &SystemHintTurn,
    enabled_sections: &[SystemHintSection],
    state: &mut HintSectionState,
    host: &Host,
    text: &TextProcessing,
) -> Result<Option<Arc<SystemHint>>, SystemHintError> {
    let mut sections = vec![];
    let mut knowledge_revision = None;
    let mut initiative_validation = None;
    let last_user = turn
        .conversation
        .messages
        .iter()
        .rev()
        .find(|m| m.role == HintMessageRole::User)
        .and_then(|m| m.content.as_deref());
    for section in enabled_sections {
        host.check()?;
        let body = match section {
            SystemHintSection::GeneralInfo => {
                match (&turn.runtime.environment, &turn.runtime.model) {
                    (Some(env), Some(model)) => {
                        Some(general_info(env, model, turn.runtime.profile)?)
                    }
                    _ => None,
                }
            }
            SystemHintSection::Seasonal => match &turn.runtime.environment {
                Some(env) => seasonal_hint(env, turn.runtime.profile)?,
                None => None,
            },
            SystemHintSection::Space => match &turn.conversation.space {
                Some(space) => space_hint(space, turn.runtime.profile)?,
                None => None,
            },
            SystemHintSection::Language => turn
                .conversation
                .interaction
                .language
                .as_deref()
                .map(language_hint)
                .transpose()?,
            SystemHintSection::InteractionMode => turn
                .conversation
                .interaction
                .mode
                .map(|mode| state.mode.render(mode))
                .transpose()?,
            SystemHintSection::Vocabulary => match (
                &turn.conversation.interaction.vocabulary,
                turn.conversation.interaction.mode,
            ) {
                (Some(vocabulary), Some(mode)) => vocabulary_hint(last_user, vocabulary, mode)?,
                _ => None,
            },
            SystemHintSection::ActiveSkills => turn
                .agent
                .skills
                .as_ref()
                .and_then(|skills| active_skills_hint(skills, turn.runtime.profile)),
            SystemHintSection::ActiveFlow => turn
                .agent
                .skills
                .as_ref()
                .and_then(|skills| skills.flow.as_ref())
                .map(|flow| active_flow_hint(flow, turn.runtime.profile))
                .transpose()?
                .flatten(),
            SystemHintSection::AvailableSkills => skills::compose(turn, host, text).await?,
            SystemHintSection::ActiveIntents => match &turn.agent.intents {
                Some(intents) => intents_hint(intents, turn.runtime.now, turn.runtime.profile)?,
                None => None,
            },
            SystemHintSection::ChatGuidance => guidance::compose(turn, host).await?,
            SystemHintSection::RelatedKnowledge => {
                let section =
                    knowledge::compose(turn, last_user, &mut state.knowledge, host).await?;
                knowledge_revision = section.revision;
                section.body
            }
            SystemHintSection::Initiative => {
                let section = initiative::compose(turn, host).await?;
                initiative_validation = section.validation;
                section.body
            }
        };
        if let Some(body) = body {
            sections.push((*section, body));
        }
    }
    if let Some(revision) = knowledge_revision {
        knowledge::validate(
            revision,
            &turn.conversation.scope,
            &mut state.knowledge,
            host,
            &mut sections,
        )
        .await?;
    }
    if let Some(validation) = initiative_validation {
        initiative::validate(validation, &turn.conversation.scope, host, &mut sections).await?;
    }
    host.check()?;
    Ok(super::rendering::assemble_system_hint(&sections))
}
