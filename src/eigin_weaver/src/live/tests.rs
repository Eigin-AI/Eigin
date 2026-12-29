use super::model::{Model, Page};
use crossterm::event::KeyCode::*;
use eigin_weaver::{Attempts, Delivery, Duty, Snapshot, State};

fn snapshot(track: &str, ids: impl IntoIterator<Item = u32>) -> Option<Snapshot> {
    let mut state = None;
    for id in ids {
        let duty = Duty {
            id: format!("test-{id}"),
            owner: "Ops".into(),
            next: "Review".into(),
            state: State::Active,
            attempts: Attempts::Unknown,
            delivery: Delivery::Unknown,
            progress: None,
        };
        state = Some(Snapshot::record(state, track.into(), duty).unwrap());
    }
    state
}

#[test]
fn navigation_survives_reordering_but_never_transfers_selection() {
    let mut m = Model::default();
    m.update(snapshot("test", 1..=10));
    m.key(Char('9'));
    m.key(Esc);
    m.key(Down);
    m.key(Down);
    m.key(Enter);
    assert_eq!(m.task().unwrap().duty.id, "test-10");
    m.update(snapshot("test", [10, 2, 11]));
    assert_eq!(m.task().unwrap().number, 10);
    assert_eq!(m.page, Page::Task);
    m.key(Enter);
    m.update(snapshot("test", [11, 2]));
    assert_eq!(m.page, Page::Overview);
    m.key(Enter);
    assert!(m.task().is_none());
    m.key(Char('2'));
    assert_eq!(m.task().unwrap().duty.id, "test-2");
    m.update(None);
    assert!(m.tasks.is_empty());
    assert_eq!(m.page, Page::Tracks);
}

#[test]
fn browsing_a_plan_never_opens_another_tracks_task() {
    let mut m = Model::default();
    m.tracks = ["a", "b"]
        .map(|id| super::plan::Track {
            id: id.into(),
            name: id.into(),
            goal: String::new(),
            milestones: vec![],
        })
        .into();
    m.update(snapshot("a", [1]));
    for key in [Char('t'), Down, Enter, Char('1'), Enter] {
        m.key(key);
    }
    assert_eq!(m.page, Page::Plan);
    assert_eq!(m.browsing.as_deref(), Some("b"));
    assert_eq!(m.local.as_deref(), Some("a"));
    assert!(m.task().is_none());
}

#[test]
fn full_goal_returns_to_the_same_task_or_plan() {
    let mut m = Model::default();
    m.update(snapshot("test", [1, 2]));
    m.key(Down);
    for page in [Page::Overview, Page::Plan] {
        m.page = page;
        m.key(Char('i'));
        assert_eq!(m.page, Page::Goal);
        m.key(Esc);
        assert_eq!(m.page, page);
        assert_eq!(m.task().unwrap().number, 2);
    }
}

#[test]
fn terminal_restores_on_error_and_unwind() {
    fn fail(panic: bool) -> anyhow::Result<()> {
        let _terminal = super::terminal::Restore::enter()?;
        assert!(!panic, "synthetic failure");
        anyhow::bail!("synthetic failure")
    }
    if let Ok(mode) = std::env::var("WEAVER_TEST_TERMINAL_FAILURE") {
        if mode == "panic" {
            assert!(std::panic::catch_unwind(|| fail(true)).is_err());
        } else {
            assert!(fail(false).is_err());
        }
        return;
    }
    let status = std::process::Command::new("python3")
        .args(["-I", "tests/terminal_failure.py"])
        .arg(std::env::current_exe().unwrap())
        .status()
        .unwrap();
    assert!(status.success());
}
