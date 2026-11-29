use super::super::*;

fn environment(month: u32, day: u32) -> SystemHintEnvironment {
    SystemHintEnvironment {
        local_year: 2026,
        local_month: month,
        local_day: day,
        local_time_display: "Friday, 27 November 2026 at 14:30".into(),
        time_zone_display: "CET".into(),
        time_zone_identifier: None,
        region: Some("DK".into()),
    }
}

#[test]
fn general_information_matches_current_full_and_compact_output() {
    let env = environment(11, 27);
    let mut model = SystemHintModel {
        model_name: "Test model".into(),
        provider_name: "Local provider".into(),
        is_local: true,
    };
    assert_eq!(
        compose_environment(&env, &model, SystemHintProfile::Full).unwrap(),
        "Local time: Friday, 27 November 2026 at 14:30 (CET)\nProvider: Local provider (on-device)\nModel: Test model"
    );
    // The existing compact template says locally even when the selected provider is remote.
    model.is_local = false;
    assert_eq!(
        compose_environment(&env, &model, SystemHintProfile::Small).unwrap(),
        "Friday, 27 November 2026 at 14:30 (CET). Running locally on Test model. The user can add cloud AI providers for more capability."
    );
    assert!(
        !compose_environment(&env, &model, SystemHintProfile::Full)
            .unwrap()
            .contains("on-device")
    );
}

#[test]
fn space_budget_counts_graphemes_and_preserves_unescaped_content() {
    let mut space = SystemHintSpace {
        name: "Home".into(),
        instructions: String::new(),
    };
    assert_eq!(
        compose_space(&space, SystemHintProfile::Full).unwrap(),
        None
    );
    space.instructions = "👩🏽‍💻".repeat(120);
    let exact = format!(
        "You are chatting in the \"Home\" space.\n\n{}",
        space.instructions
    );
    assert_eq!(
        compose_space(&space, SystemHintProfile::Small)
            .unwrap()
            .unwrap(),
        exact
    );
    space.instructions.push('x');
    assert_eq!(
        compose_space(&space, SystemHintProfile::Small)
            .unwrap()
            .unwrap(),
        exact + "…"
    );
    space.instructions = "<instructions>\ne\u{301}\n</instructions>".into();
    assert!(
        compose_space(&space, SystemHintProfile::Full)
            .unwrap()
            .unwrap()
            .ends_with(&space.instructions)
    );
}

#[test]
fn language_uses_catalog_wording_without_escaping() {
    assert_eq!(
        compose_language("Danish").unwrap(),
        "The user prefers you speak in Danish."
    );
    assert_eq!(
        compose_language("").unwrap(),
        "The user prefers you speak in ."
    );
}

#[test]
fn mode_state_tracks_first_use_changes_and_independent_sessions() {
    use SystemHintInteractionMode::*;
    let mut state = ModeSession::default();
    assert_eq!(
        state.render(Text).unwrap(),
        "The user is in text chat. You may use formatting, markdown, lists, and code blocks as appropriate."
    );
    assert_eq!(state.render(Text).unwrap(), "User is in text chat.");
    assert_eq!(
        state.render(Dictation).unwrap(),
        "The user is dictating via speech-to-text. There may be transcription errors — infer intended meaning from context rather than taking words literally."
    );
    assert_eq!(
        state.render(Dictation).unwrap(),
        "User is dictating — expect transcription noise."
    );
    assert!(state.render(Text).unwrap().starts_with("The user"));
    assert!(
        ModeSession::default()
            .render(Text)
            .unwrap()
            .starts_with("The user")
    );
    for mode in [LiveCall, Headless] {
        let full = state.render(mode).unwrap();
        let short = state.render(mode).unwrap();
        assert!(!full.is_empty());
        assert_ne!(full, short);
    }
}

#[test]
fn seasonal_windows_keep_lead_days_and_overlap_precedence() {
    let profile = SystemHintProfile::Full;
    assert!(
        compose_season(&environment(12, 16), profile)
            .unwrap()
            .is_none()
    );
    let christmas = compose_season(&environment(12, 17), profile)
        .unwrap()
        .unwrap();
    assert_eq!(
        compose_season(&environment(12, 26), profile)
            .unwrap()
            .unwrap(),
        christmas
    );
    let new_year = compose_season(&environment(12, 27), profile)
        .unwrap()
        .unwrap();
    assert_ne!(new_year, christmas);
    assert_eq!(
        compose_season(&environment(12, 31), profile)
            .unwrap()
            .unwrap(),
        new_year
    );
    assert!(
        compose_season(&environment(1, 1), profile)
            .unwrap()
            .is_none()
    );
    // Easter Sunday is April 5, 2026; Fastelavn is February 15.
    assert!(
        compose_season(&environment(2, 7), profile)
            .unwrap()
            .is_none()
    );
    assert!(
        compose_season(&environment(2, 8), profile)
            .unwrap()
            .is_some()
    );
    assert!(
        compose_season(&environment(2, 15), profile)
            .unwrap()
            .is_some()
    );
    assert!(
        compose_season(&environment(2, 16), profile)
            .unwrap()
            .is_none()
    );
    assert!(
        compose_season(&environment(3, 28), profile)
            .unwrap()
            .is_none()
    );
    assert!(
        compose_season(&environment(3, 29), profile)
            .unwrap()
            .is_some()
    );
    assert!(
        compose_season(&environment(4, 6), profile)
            .unwrap()
            .is_some()
    );
    assert!(
        compose_season(&environment(4, 7), profile)
            .unwrap()
            .is_none()
    );
}

#[test]
fn seasonal_region_resolution_uses_device_facts_with_timezone_fallback() {
    for (region, zone, expected) in [
        (Some("DK"), "America/New_York", true),
        (Some("dk"), "UTC", true),
        (None, "Europe/Copenhagen", true),
        (Some("US"), "Europe/Copenhagen", true),
        (Some("US"), "America/New_York", false),
        (None, "America/New_York", false),
    ] {
        let mut env = environment(7, 1);
        env.region = region.map(str::to_owned);
        env.time_zone_identifier = Some(zone.into());
        assert_eq!(
            compose_season(&env, SystemHintProfile::Full)
                .unwrap()
                .is_some(),
            expected
        );
    }
}

#[test]
fn seasonal_sources_require_region_profile_and_supported_calendar() {
    let mut env = environment(7, 1);
    assert!(
        compose_season(&env, SystemHintProfile::Full)
            .unwrap()
            .is_some()
    );
    assert!(
        compose_season(&env, SystemHintProfile::Small)
            .unwrap()
            .is_none()
    );
    env.region = None;
    assert!(
        compose_season(&env, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
    env.region = Some("US".into());
    assert!(
        compose_season(&env, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
    env.region = Some("DK".into());
    env.local_year = 2037;
    env.local_month = 4;
    env.local_day = 5;
    assert!(
        compose_season(&env, SystemHintProfile::Full)
            .unwrap()
            .is_none()
    );
}

fn compose_environment(
    environment: &SystemHintEnvironment,
    model: &SystemHintModel,
    profile: SystemHintProfile,
) -> Result<String, SystemHintError> {
    let mut turn = super::composer::turn();
    turn.runtime.environment = Some(environment.clone());
    turn.runtime.model = Some(model.clone());
    turn.runtime.profile = profile;
    Ok(super::operation::simple(SystemHintSection::GeneralInfo, turn)?.unwrap())
}

fn compose_space(
    space: &SystemHintSpace,
    profile: SystemHintProfile,
) -> Result<Option<String>, SystemHintError> {
    let mut turn = super::composer::turn();
    turn.conversation.space = Some(space.clone());
    turn.runtime.profile = profile;
    super::operation::simple(SystemHintSection::Space, turn)
}

fn compose_language(language: &str) -> Result<String, SystemHintError> {
    let mut turn = super::composer::turn();
    turn.conversation.interaction.language = Some(language.into());
    Ok(super::operation::simple(SystemHintSection::Language, turn)?.unwrap())
}

fn compose_season(
    environment: &SystemHintEnvironment,
    profile: SystemHintProfile,
) -> Result<Option<String>, SystemHintError> {
    let mut turn = super::composer::turn();
    turn.runtime.environment = Some(environment.clone());
    turn.runtime.profile = profile;
    super::operation::simple(SystemHintSection::Seasonal, turn)
}

struct ModeSession(std::sync::Arc<SystemHintComposer>);

impl Default for ModeSession {
    fn default() -> Self {
        Self(super::operation::composer(
            SystemHintSection::InteractionMode,
        ))
    }
}

impl ModeSession {
    fn render(&mut self, mode: SystemHintInteractionMode) -> Result<String, SystemHintError> {
        let mut turn = super::composer::turn();
        turn.conversation.interaction.mode = Some(mode);
        Ok(super::operation::run(
            self.0.clone(),
            turn,
            super::operation::Boundary::disconnected(),
        )?
        .unwrap())
    }
}
