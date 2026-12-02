use crate::prompts::catalog::PromptCatalogError;
use crate::system_hints::render;

/// Interaction style supplied by the host for a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SystemHintInteractionMode {
    Text,
    Dictation,
    LiveCall,
    Headless,
}

impl SystemHintInteractionMode {
    fn template(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Dictation => "dictation",
            Self::LiveCall => "live_call",
            Self::Headless => "headless",
        }
    }
}

/// Session-local mode reminder state, shared across context profiles.
#[derive(Clone, Default)]
pub struct InteractionHintState {
    last_mode: Option<SystemHintInteractionMode>,
}

impl InteractionHintState {
    /// Emits full guidance on first use or a mode change, then short reminders.
    pub fn render(
        &mut self,
        mode: SystemHintInteractionMode,
    ) -> Result<String, PromptCatalogError> {
        let suffix = if self.last_mode == Some(mode) {
            "_short"
        } else {
            ""
        };
        let result = render(
            &format!("interaction_mode/{}{suffix}", mode.template()),
            &[],
        );
        self.last_mode = Some(mode);
        result
    }
}
