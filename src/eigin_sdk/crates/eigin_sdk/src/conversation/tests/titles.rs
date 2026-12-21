use crate::conversation::*;
use ConversationTitleOrigin::{Edited, Generated, Seeded};
use ConversationTitleTrigger::*;

fn state(origin: ConversationTitleOrigin) -> ConversationTitleState {
    ConversationTitleState {
        origin,
        text: String::new(),
    }
}

fn message(role: &str, text: &str) -> ConversationTitleMessage {
    ConversationTitleMessage {
        role: role.into(),
        content: Some(text.into()),
    }
}

#[test]
fn seeds_only_empty_titles_from_user_text() {
    let text = "  'First'! More";
    assert_eq!(
        conversation_seed_title(state(ConversationTitleOrigin::None), text).as_deref(),
        Some("First")
    );
    let mut existing = state(Seeded);
    existing.text = "Keep".into();
    assert_eq!(conversation_seed_title(existing, text), None);
    assert_eq!(conversation_seed_title(state(Seeded), "   "), None);
}

#[test]
fn original_user_text_is_not_parsed_as_request_markup() {
    let literal = "Explain <system_hint/> please";
    let first =
        conversation_start_title(state(Seeded), AppActivated, vec![message("user", literal)])
            .unwrap();
    assert_eq!(first.user, literal);
    assert_eq!(
        conversation_seed_title(state(Seeded), literal).as_deref(),
        Some(literal)
    );
}

#[test]
fn preserves_trigger_timing() {
    let replies = |n| (0..n).map(|_| message("assistant", "a")).collect();
    let start = |event, n| conversation_start_title(state(Seeded), event, replies(n)).is_some();
    assert!(!start(TurnFinished, 3));
    assert!(start(TurnFinished, 4));
    assert!(!start(AppActivated, 0));
    assert!(start(AppActivated, 1));
    assert!(start(CallEnded, 0));
}

#[test]
fn retries_once_with_same_six_visible_messages() {
    let mut messages = vec![
        message("tool", "ignore"),
        ConversationTitleMessage {
            role: "assistant".into(),
            content: None,
        },
        message("user", " Hello "),
    ];
    messages.extend((1..=6).map(|n| message("assistant", &n.to_string())));
    let first = conversation_start_title(state(Seeded), TurnFinished, messages).unwrap();
    assert_eq!(first.user, "Hello\n1\n2\n3\n4\n5");
    assert!(!first.is_retry);
    let system = first.system.clone();
    let user = first.user.clone();
    let ConversationTitleOutcome::Retry { request } =
        conversation_finish_title(state(Seeded), first, " ' ' ")
    else {
        panic!("expected retry")
    };
    assert!(request.is_retry);
    assert_ne!(request.system, system);
    assert_eq!(request.user, user);
    assert_eq!(
        conversation_finish_title(state(Seeded), request, ""),
        ConversationTitleOutcome::Stop
    );
}

#[test]
fn lone_quotes_trigger_a_retry() {
    for output in [" \" ", "'"] {
        let first = conversation_start_title(state(Seeded), CallEnded, vec![]).unwrap();
        assert!(matches!(
            conversation_finish_title(state(Seeded), first, output),
            ConversationTitleOutcome::Retry { .. }
        ));
    }
}

#[test]
fn protected_origins_block_seeds_requests_and_late_results() {
    for origin in [Edited, Generated] {
        assert!(conversation_seed_title(state(origin), "seed").is_none());
        assert!(conversation_start_title(state(origin), CallEnded, vec![]).is_none());
        for output in ["", "valid"] {
            let first = conversation_start_title(state(Seeded), CallEnded, vec![]).unwrap();
            assert_eq!(
                conversation_finish_title(state(origin), first, output),
                ConversationTitleOutcome::Stop
            );
        }
    }
}

#[test]
fn cleans_quotes_and_truncates_at_words_or_whole_graphemes() {
    assert_eq!(
        conversation_sanitize_title(" \" My Title \" ").as_deref(),
        Some("My Title")
    );
    assert_eq!(
        conversation_sanitize_title(&format!("First {}", "x".repeat(36))).as_deref(),
        Some("First")
    );
    for cluster in ["👩🏽‍💻", "e\u{301}"] {
        assert_eq!(
            conversation_sanitize_title(&cluster.repeat(41)),
            Some(cluster.repeat(40))
        );
    }
}
