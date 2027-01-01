//! Run both start modes across real linked worktrees and terminals.
#[test]
fn foreground_sessions() {
    let status = std::process::Command::new("python3")
        .args([
            "-I",
            "tests/start_terminal.py",
            env!("CARGO_BIN_EXE_weaver"),
        ])
        .status()
        .expect("Python 3 is required for the PTY fixture");
    assert!(status.success());
}

fn observation(cases: &[&str]) {
    let status = std::process::Command::new("python3")
        .args(["-I", "tests/start_observe.py"])
        .args(cases)
        .arg(env!("CARGO_BIN_EXE_weaver"))
        .status()
        .expect("Python 3 is required for the PTY fixture");
    assert!(status.success());
}

#[test]
fn selected_track() {
    observation(&["Selected"]);
}

#[test]
fn native_observation() {
    observation(&[
        "Assignments.test_assignment_cycle",
        "Assignments.test_pending_restart",
        "Assignments.test_delivery_reports",
        "Assignments.test_delivery_phones",
        "Assignments.test_pending_history",
        "Assignments.test_wake_history",
        "Assignments.test_unsafe_history_and_unseen_draft",
        "Assignments.test_pending_decision",
        "Assignments.test_working_notice",
        "Assignments.test_working_event",
        "Assignments.test_competing_finish",
        "Assignments.test_question_and_goals",
        "Assignments.test_receipt_overdue",
        "Assignments.test_history_worker_drift",
        "Assignments.test_pending_wait_drift",
        "Assignments.test_timer_history",
        "Assignments.test_budget_summary",
        "Assignments.test_unreadable_goals",
        "Assignments.test_replacement_preview",
        "Assignments.test_invalid_request",
        "Assignments.test_pending_privacy",
        "Assignments.test_untrusted_summary",
        "Assignments.test_malformed_summary_event",
        "Assignments.test_goals_footer",
        "Assignments.test_solo_preview_gap",
        "Assignments.test_rearm_under_blocker",
        "Assignments.test_preview_observations",
        "Assignments.test_unproven_completion",
        "Assignments.test_missing_and_skipped",
        "Assignments.test_mid_sample_replacement",
        "Assignments.test_control_stream",
        "Assignments.test_stale_detail_socket",
        "Assignments.test_coverage_fences",
        "Assignments.test_human_blocker",
        "Observation.test_consent_and_coverage",
        "Observation.test_compact_dashboards",
        "Observation.test_private_defaults",
        "Observation.test_off",
        "Observation.test_silent_owner",
        "Observation.test_batched_status",
        "Observation.test_invalid_endpoints",
        "Observation.test_legacy_view",
        "Observation.test_cancel_read",
        "Observation.test_second_worker",
        "Observation.test_uncertain",
        "Observation.test_transitions",
        "Observation.test_editor_evidence",
    ]);
}

#[test]
#[ignore = "requires one elapsed minute"]
fn verified_minute() {
    observation(&["PortableOwner.test_elapsed_minute"]);
}

#[test]
#[ignore = "requires one elapsed minute"]
fn verified_home_minute() {
    observation(&["HomeOwner.test_elapsed_minute"]);
}

#[test]
#[ignore = "requires one elapsed minute after assignments"]
fn assignment_minute() {
    observation(&["Assignments.test_assignment_minute"]);
}
