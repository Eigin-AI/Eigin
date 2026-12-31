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
    m.update(snapshot("test", 1..=10), Ok(None));
    m.key(Char('9'));
    m.key(Esc);
    m.key(Down);
    m.key(Down);
    m.key(Enter);
    assert_eq!(m.task().unwrap().duty.id, "test-10");
    m.update(snapshot("test", [10, 2, 11]), Ok(None));
    assert_eq!(m.task().unwrap().number, 10);
    assert_eq!(m.page, Page::Task);
    m.key(Left);
    assert_eq!(m.page, Page::Overview);
    m.key(Right);
    assert_eq!(m.page, Page::Task);
    m.update(snapshot("test", [11, 2]), Ok(None));
    assert_eq!(m.page, Page::Overview);
    m.key(Enter);
    assert!(m.task().is_none());
    m.key(Char('2'));
    assert_eq!(m.task().unwrap().duty.id, "test-2");
    m.update(None, Ok(None));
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
    m.update(snapshot("a", [1]), Ok(None));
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
    m.update(snapshot("test", [1, 2]), Ok(None));
    m.key(Down);
    for page in [Page::Overview, Page::Plan] {
        m.page = page;
        m.key(Char(if page == Page::Overview { 'g' } else { 'i' }));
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

#[test]
fn finished_selection_tracks_identity_and_never_opens_a_substitute() {
    let mut m = Model::default();
    let completed = |ids: &[u32]| {
        let mut state = snapshot("test", ids.iter().copied()).unwrap();
        for task in &mut state.duties {
            if task.id != "test-1" {
                task.state = State::Complete;
            }
        }
        Some(state)
    };
    m.update(completed(&[1, 2, 3]), Ok(None));
    for key in [Char('f'), Down, Enter, Down] {
        m.key(key);
    }
    m.update(completed(&[3, 1, 2]), Ok(None));
    assert_eq!(m.page, Page::Result);
    assert_eq!(m.finished.current().unwrap().id, "test-3");
    assert_eq!(m.scroll, 1);
    m.update(completed(&[1, 2]), Ok(None));
    assert_eq!(m.page, Page::Finished);
    m.update(completed(&[1]), Ok(None));
    m.key(Enter);
    assert_eq!(m.page, Page::Finished);
    m.key(Esc);
    assert_eq!(m.task().unwrap().duty.id, "test-1");
    m.key(Char('f'));
    m.update(snapshot("other", [2]), Ok(None));
    assert_eq!(m.page, Page::Overview);
    assert!(m.finished.current().is_none());
}
