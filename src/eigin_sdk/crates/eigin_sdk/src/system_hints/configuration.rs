use std::collections::HashSet;

/// Built-in sections available to a system-hint configuration.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, uniffi::Enum)]
pub enum SystemHintSection {
    GeneralInfo,
    Seasonal,
    Space,
    Language,
    InteractionMode,
    Vocabulary,
    ActiveSkills,
    ActiveFlow,
    AvailableSkills,
    ActiveIntents,
    ChatGuidance,
    RelatedKnowledge,
    Initiative,
}

impl SystemHintSection {
    /// Model-visible heading used by the existing hint format.
    pub fn title(self) -> &'static str {
        match self {
            Self::GeneralInfo => "General info",
            Self::Seasonal => "Seasonal",
            Self::Space => "Space",
            Self::Language => "Language",
            Self::InteractionMode => "Interaction mode",
            Self::Vocabulary => "Vocabulary hints",
            Self::ActiveSkills => "Active skills",
            Self::ActiveFlow => "Active flow",
            Self::AvailableSkills => "Available skills",
            Self::ActiveIntents => "Active intents",
            Self::ChatGuidance => "Other guidance",
            Self::RelatedKnowledge => "Related knowledge",
            Self::Initiative => "Scheduled initiative",
        }
    }
}

/// Context budget selected by turn preparation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, uniffi::Enum)]
pub enum SystemHintProfile {
    Full,
    Small,
}

/// Invalid section configuration.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum SystemHintConfigurationError {
    /// A stateful section may only run once in each profile.
    #[error("Duplicate {section:?} section in {profile:?} profile")]
    DuplicateSection {
        section: SystemHintSection,
        profile: SystemHintProfile,
    },
}

/// Immutable ordered section lists; availability is evaluated separately per turn.
#[derive(Clone, Debug)]
pub struct SystemHintConfiguration {
    full: Vec<SystemHintSection>,
    small: Vec<SystemHintSection>,
}

impl SystemHintConfiguration {
    /// Validates a host-selected subset and ordering of built-in sections.
    pub fn new(
        full: Vec<SystemHintSection>,
        small: Vec<SystemHintSection>,
    ) -> Result<Self, SystemHintConfigurationError> {
        for (profile, sections) in [
            (SystemHintProfile::Full, &full),
            (SystemHintProfile::Small, &small),
        ] {
            let mut seen = HashSet::new();
            for section in sections {
                if !seen.insert(*section) {
                    return Err(SystemHintConfigurationError::DuplicateSection {
                        section: *section,
                        profile,
                    });
                }
            }
        }
        Ok(Self { full, small })
    }

    /// Returns the ordered sections requested for this profile.
    pub fn sections(&self, profile: SystemHintProfile) -> &[SystemHintSection] {
        match profile {
            SystemHintProfile::Full => &self.full,
            SystemHintProfile::Small => &self.small,
        }
    }
}

impl Default for SystemHintConfiguration {
    fn default() -> Self {
        use SystemHintSection::*;
        Self {
            full: vec![
                GeneralInfo,
                Seasonal,
                Space,
                Language,
                InteractionMode,
                Vocabulary,
                ActiveSkills,
                ActiveFlow,
                AvailableSkills,
                ActiveIntents,
                ChatGuidance,
                RelatedKnowledge,
                Initiative,
            ],
            small: vec![
                GeneralInfo,
                Language,
                Space,
                InteractionMode,
                Vocabulary,
                ActiveIntents,
                RelatedKnowledge,
                Initiative,
            ],
        }
    }
}
