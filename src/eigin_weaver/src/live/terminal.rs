use super::{input, model, view};
use crate::local::Repository;
use anyhow::{Result, ensure};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    event::{self, DisableBracketedPaste, EnableBracketedPaste, Event},
    execute,
    style::Print,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{Terminal, TerminalOptions, Viewport, backend::CrosstermBackend};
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

/// Open the interactive foreground view.
pub(crate) fn dashboard(
    repo: &Repository,
    session: &mut crate::start::Session,
    stop: Arc<AtomicBool>,
) -> Result<()> {
    run_loop(repo, None, None, None, Some(session), stop)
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
    let stop = Arc::new(AtomicBool::new(false));
    for &signal in signal_hook::consts::TERM_SIGNALS {
        signal_hook::flag::register(signal, stop.clone())?;
    }
    run_loop(repo, bindings, heartbeat, progress, None, stop)
}

fn run_loop(
    repo: &Repository,
    bindings: Option<&Path>,
    heartbeat: Option<&Path>,
    progress: Option<&Path>,
    mut session: Option<&mut crate::start::Session>,
    stop: Arc<AtomicBool>,
) -> Result<()> {
    let mut model = model::Model::default();
    model.direction.open_progress(repo, progress)?;
    let label = session.as_ref().map(|s| s.label());
    let _restore = Restore::enter()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut screen = if label.is_some() {
        let (w, h) = terminal::size()?;
        Terminal::with_options(
            backend,
            TerminalOptions {
                viewport: Viewport::Fixed(view::dashboard_area(w, h)),
            },
        )?
    } else {
        Terminal::new(backend)?
    };
    model.heartbeat.path = heartbeat.map(Path::to_path_buf);
    let mut refresh = Instant::now();
    let mut dirty = true;
    let mut drawn = None;
    let mut pending = None;
    while !stop.load(Ordering::Relaxed) {
        if let Some(s) = session.as_mut()
            && !s.poll()?
        {
            let mut recovery = Terminal::new(CrosstermBackend::new(io::stdout()))?;
            return super::recovery::show(&model, &mut recovery, &stop);
        }
        if let Some(event) = pending.take() {
            if !read_input(event, &mut model, repo, drawn, label.is_some())? {
                break;
            }
            dirty = true;
        }
        if Instant::now() >= refresh {
            model.refresh(repo, bindings);
            refresh = Instant::now() + Duration::from_secs(1);
            dirty = true;
        }
        if dirty {
            if let Some(label) = label {
                let (w, h) = terminal::size()?;
                let area = view::dashboard_area(w, h);
                if drawn != Some((area.width, area.height)) {
                    screen.resize(area)?;
                }
                screen.draw(|frame| draw(frame, &mut model, &mut drawn))?;
                let hint: String = label.chars().take(w.into()).collect();
                execute!(
                    io::stdout(),
                    MoveTo(0, area.height),
                    Print(format!("{hint:<width$}", width = usize::from(w))),
                    Hide
                )?;
            } else {
                screen.draw(|frame| draw(frame, &mut model, &mut drawn))?;
            }
            dirty = false;
        }
        if event::poll(Duration::from_millis(100))? {
            // Poll the owner again before dispatching a key that may save or discard text.
            pending = Some(event::read()?);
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
    event: Event,
    model: &mut model::Model,
    repo: &Repository,
    drawn: Option<(u16, u16)>,
    dashboard: bool,
) -> Result<bool> {
    let (width, height) = terminal::size()?;
    let size = (width, height.saturating_sub(u16::from(dashboard)));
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
