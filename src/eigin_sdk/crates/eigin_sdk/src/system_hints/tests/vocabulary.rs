use super::super::*;

#[test]
fn vocabulary_requires_spoken_mode_and_marks_fuzzy_guesses() {
    let entries = vec![HintVocabularyEntry {
        word: "Eigin".into(),
        aliases: vec![],
    }];
    assert!(
        compose_vocabulary(Some("eigen"), &entries, SystemHintInteractionMode::Text)
            .unwrap()
            .is_none()
    );
    assert!(
        compose_vocabulary(None, &entries, SystemHintInteractionMode::Dictation)
            .unwrap()
            .is_none()
    );
    assert!(
        compose_vocabulary(
            Some("eigen"),
            &entries,
            SystemHintInteractionMode::Dictation
        )
        .unwrap()
        .unwrap()
        .ends_with("- eigen → Eigin?")
    );
    let aliases = vec![HintVocabularyEntry {
        word: "Eigin".into(),
        aliases: vec!["eigen".into()],
    }];
    assert!(
        compose_vocabulary(Some("eigen"), &aliases, SystemHintInteractionMode::LiveCall)
            .unwrap()
            .unwrap()
            .ends_with("- eigen → Eigin")
    );
}

fn compose_vocabulary(
    transcript: Option<&str>,
    vocabulary: &[HintVocabularyEntry],
    mode: SystemHintInteractionMode,
) -> Result<Option<String>, SystemHintError> {
    let mut turn = super::composer::turn();
    turn.conversation.interaction.mode = Some(mode);
    turn.conversation.interaction.vocabulary = Some(vocabulary.to_vec());
    if let Some(text) = transcript {
        turn.conversation.messages.push(HintMessage {
            role: HintMessageRole::User,
            content: Some(text.into()),
        });
    }
    super::operation::simple(SystemHintSection::Vocabulary, turn)
}
