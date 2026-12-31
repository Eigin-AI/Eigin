use super::{input, model, view};
use crate::local::Repository;
use anyhow::{Result, ensure};
use crossterm::{
    cursor::Show,
    event::{self, DisableBracketedPaste, EnableBracketedPaste, Event},
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use std::{
    io::{self, IsTerminal},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

pub(super) struct Restore;

impl Restore {
    pub(super) fn enter() -> Result<Self> {
        terminal::enable_raw_mode()?;
        let guard = Self;
        execute!(io::stdout(), EnterAlternateScreen, EnableBracketedPaste)?;
        Ok(guard)
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        let _ = execute!(
            io::stdout(),
            DisableBracketedPaste,
            Show,
            LeaveAlternateScreen
        );
        let _ = terminal::disable_raw_mode();
    }
}

pub(super) fn run(
    repo: &Repository,
    bindings: Option<&Path>,
    heartbeat: Option<&Path>,
    progress: Option<&Path>,
) -> Result<()> {
    ensure!(
        io::stdin().is_terminal() && io::stdout().is_terminal(),
        "weaver live requires an interactive terminal"
    );
    let mut model = model::Model::default();
    model.direction.open_progress(repo, progress)?;
    let stop = Arc::new(AtomicBool::new(false));
    for &signal in signal_hook::consts::TERM_SIGNALS {
        signal_hook::flag::register(signal, stop.clone())?;
    }
    let _restore = Restore::enter()?;
    let mut screen = ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(io::stdout()))?;
    model.heartbeat.path = heartbeat.map(Path::to_path_buf);
    let mut refresh = Instant::now();
    let mut dirty = true;
    let mut drawn = None;
    while !stop.load(Ordering::Relaxed) {
        if Instant::now() >= refresh {
            model.refresh(repo, bindings);
            refresh = Instant::now() + Duration::from_secs(1);
            dirty = true;
        }
        if dirty {
            screen.draw(|frame| draw(frame, &mut model, &mut drawn))?;
            dirty = false;
        }
        if !event::poll(Duration::from_millis(100))? {
            continue;
        }
        dirty = true;
        if !read_input(&mut model, repo, drawn)? {
            break;
        }
    }
    Ok(())
}

fn draw(frame: &mut ratatui::Frame, model: &mut model::Model, drawn: &mut Option<(u16, u16)>) {
    let area = frame.area();
    let size = (area.width, area.height);
    if *drawn != Some(size) {
        model.direction.resized();
        model.outbox.resized();
        *drawn = Some(size);
    }
    view::draw(frame, model);
}

fn read_input(
    model: &mut model::Model,
    repo: &Repository,
    drawn: Option<(u16, u16)>,
) -> Result<bool> {
    let event = event::read()?;
    let size = terminal::size()?;
    if matches!(event, Event::Resize(..)) || drawn != Some(size) {
        model.direction.resized();
        model.outbox.resized();
        return Ok(true);
    }
    Ok(input::handle(
        event,
        model,
        repo,
        view::too_small(size.0, size.1, model),
    ))
}
