//! Drive the native recording loop across real process and filesystem boundaries.
#[path = "watch/fixture.rs"]
mod fixture;
use fixture::{Fixture, now, pin, read, write};
use serde_json::json;
use std::{fs, thread, time::Duration};

const TIMER: &str = "Weaver Ops: next check";

#[test]
fn foreign_footer_cannot_record_a_due_wake() {
    let mut f = Fixture::new();
    f.timer(TIMER);
    let original = f.sample["editor"].take();
    f.sample["editor"] = json!(
        original
            .as_str()
            .unwrap()
            .replace(f.root.to_str().unwrap(), "~/Repositories/eigin")
    );
    f.start();
    f.expect("editor", 4);
    assert_eq!(f.journal()["attempts"], json!([]));
    f.sample["editor"] = original;
    f.expect("recorded", 6);
}

#[test]
fn one_lock_and_no_stale_lock_handover() {
    let mut f = Fixture::new();
    f.start();
    assert_eq!(f.expect("idle", 4)["owner"], "native-recording");
    assert!(!f.watch().output().unwrap().status.success());
    write(&f.root.join("watch/follow.lock"), &json!(null));
    thread::sleep(Duration::from_secs(4));
    assert!(f.exited());
    assert_eq!(f.journal()["attempts"], json!([]));
}

#[test]
fn timer_draft_then_one_record_across_restart() {
    let mut f = Fixture::new();
    f.timer(TIMER);
    let editor = f.sample["editor"].take();
    f.sample["editor"] = json!("unsent draft");
    f.start();
    f.expect("editor", 4);
    f.sample["editor"] = editor;
    f.expect("recorded", 6);
    f.start();
    f.expect("cooldown", 4);
    let book = f.journal();
    assert_eq!(book["attempts"].as_array().unwrap().len(), 1);
    assert_eq!(book["attempts"][0]["wake"], json!({"follow":1}));
    assert!(!book.to_string().contains("private-fixture"));
}

#[test]
fn failed_transport_fences_every_lane_across_restart() {
    let mut f = Fixture::new();
    f.timer(TIMER);
    fs::rename(f.path("outbox"), f.path("away")).unwrap();
    f.start();
    f.expect("uncertain", 4);
    let book = f.journal();
    fs::rename(f.path("away"), f.path("outbox")).unwrap();
    f.start();
    f.expect("uncertain", 4);
    assert_eq!(f.journal(), book);
    assert!(!f.path("outbox/state.json").exists());
}

#[test]
fn explicit_block_then_release_without_task_change() {
    let mut f = Fixture::new();
    f.timer("Daniel decision: What next?");
    let block = f.cli(&[
        "heartbeat",
        "block",
        "--revision",
        "1",
        "--question",
        "What next?",
        "--why",
        "No scope",
        "--recommend",
        "Stop",
        "--resume",
        "Choose scope",
    ]);
    f.start();
    f.expect("blocked", 4);
    f.cli(&[
        "heartbeat",
        "release",
        "--id",
        block["blocker"].as_str().unwrap(),
    ]);
    f.expect("idle", 5);
    assert_eq!(f.cli(&["heartbeat", "inspect"])["revision"], 1);
}

#[test]
fn only_the_current_worker_and_original_ops_count() {
    let mut f = Fixture::new();
    let mut worker = f.sample["ops"].clone();
    worker["pane"] = json!("current");
    worker["session"] = json!("new");
    worker["terminal"] = json!("worker");
    worker["status"] = json!("working");
    write(
        &f.path("assignment.json"),
        &json!({"track":"weaver","generation":2,"mode":"active","worker":{"job":"606","pane":"current","kind":"id","pin":pin(&worker)}}),
    );
    f.start();
    f.expect("unknown", 4);
    f.sample["worker"] = worker;
    f.expect("active", 5);
    f.sample["worker"]["status"] = json!("idle");
    f.expect("idle", 5);
    f.sample["ops"]["session"] = json!("replacement");
    f.expect("unknown", 5);
    assert_eq!(f.journal()["generation"], 2);
}

#[test]
fn uncertainty_then_cooldown_and_permission_veto() {
    let mut f = Fixture::new();
    f.timer(TIMER);
    f.sample["external_uncertain"] = json!(true);
    f.start();
    f.expect("uncertain", 4);
    f.sample["external_uncertain"] = json!(false);
    f.sample["last_external_ms"] = json!(now());
    f.expect("cooldown", 5);
    f.sample["permission_pending"] = json!(true);
    f.expect("editor", 5);
    assert_eq!(f.journal()["attempts"], json!([]));
}

#[test]
#[ignore = "wall-clock parity proof: two real focused idle minutes"]
fn full_minute_then_restart_and_working_uptake() {
    let mut f = Fixture::new();
    f.start();
    f.expect("idle", 4);
    let start = std::time::Instant::now();
    f.expect("recorded", 74);
    assert!(start.elapsed() >= Duration::from_secs(59));
    let wake = read(&f.path("outbox/state.json"));
    assert_eq!(wake["wake"], "heartbeat");
    assert!(
        wake["instruction"]
            .as_str()
            .unwrap()
            .contains("Read Plan 15")
    );
    assert_eq!(wake["proof"]["focused"], true);
    assert!(wake["proof"]["elapsed_ms"].as_u64().unwrap() >= 60000);
    f.start();
    f.expect("sent", 4);
    f.sample["ops"]["status"] = json!("working");
    f.expect("active", 5);
    assert_eq!(f.journal()["phase"], "armed");
    f.sample["ops"]["status"] = json!("idle");
    assert_eq!(f.expect("cooldown", 5)["seconds"], 0);
    f.expect("recorded", 74);
    let book = f.journal();
    let attempts = book["attempts"].as_array().unwrap();
    assert_eq!(attempts.len(), 2);
    let worked = attempts[0]["working_ms"].as_i64().unwrap();
    assert!(attempts[1]["proof"]["from"].as_i64().unwrap() > worked);
    for event in attempts {
        let proof = &event["proof"];
        let elapsed = proof["elapsed_ms"].as_u64().unwrap();
        assert!(elapsed >= 60000);
        assert_eq!(proof["focused"], true);
        assert_eq!(event["recipient"], pin(&f.sample["ops"]));
        println!(
            "Focused idle: {elapsed}ms, {} samples, original pin, recording only",
            proof["samples"]
        );
    }
}

#[test]
fn no_cached_editor_or_missing_focus_can_authorize_recording() {
    let mut f = Fixture::new();
    f.timer(TIMER);
    f.start();
    thread::sleep(Duration::from_millis(2100));
    assert_eq!(f.journal()["attempts"], json!([]));
    assert_eq!(read(&f.path("health/state.json"))["status"], "unknown");
    f.sample["ops"]["focused"] = json!(null);
    f.start();
    f.expect("unknown", 4);
    f.sample["ops"]["focused"] = json!(false);
    f.sample["ops"]["status"] = json!("done");
    f.start();
    f.expect("unknown", 4);
    assert!(!f.path("outbox/state.json").exists());
}

#[test]
fn draft_at_durable_reservation_is_quarantined() {
    let mut f = Fixture::new();
    f.timer(TIMER);
    f.start();
    let start = std::time::Instant::now();
    while f.journal()["phase"] != "uncertain" {
        assert!(start.elapsed() < Duration::from_secs(3));
        thread::sleep(Duration::from_millis(80));
        if f.journal()["phase"] != "uncertain" {
            f.feed();
        }
    }
    let editor = f.sample["editor"].take();
    f.sample["editor"] = json!("typing");
    f.feed();
    f.expect("uncertain", 4);
    f.sample["editor"] = editor;
    f.start();
    f.expect("uncertain", 4);
    assert!(!f.path("outbox/state.json").exists());
}

#[test]
fn generation_rollback_and_missing_worker_declaration_are_not_empty_rosters() {
    let mut f = Fixture::new();
    let path = f.path("assignment.json");
    let old = read(&path);
    write(
        &path,
        &json!({"track":"weaver","generation":2,"mode":"active"}),
    );
    f.start();
    f.expect("unknown", 4);
    write(
        &path,
        &json!({"track":"weaver","generation":2,"mode":"pause","worker":null}),
    );
    f.start();
    f.expect("paused", 4);
    write(&path, &old);
    f.start();
    f.expect("unknown", 4);
}
