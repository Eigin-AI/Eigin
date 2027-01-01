use super::{input, model, view};
use crate::local::Repository;
use anyhow::Result;
use crossterm::{
    cursor::{MoveTo, Show},
    event::{self, DisableBracketedPaste, EnableBracketedPaste, Event},
    execute,
    style::Print,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use ratatui::{Terminal, TerminalOptions, Viewport, backend::CrosstermBackend};
use std::{
    io,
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
    inputs: super::Inputs,
) -> Result<()> {
    let mut model = model::Model::default();
    model
        .direction
        .open_progress(repo, inputs.progress.as_deref())?;
    let _restore = Restore::enter()?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut screen = {
        let (w, h) = terminal::size()?;
        Terminal::with_options(
            backend,
            TerminalOptions {
                viewport: Viewport::Fixed(view::dashboard_area(w, h, session.observing())),
            },
        )?
    };
    model.heartbeat.path = inputs.heartbeat;
    let mut refresh = Instant::now();
    let mut dirty = true;
    let mut drawn = None;
    let mut pending = None;
    while !stop.load(Ordering::Relaxed) {
        if !session.poll()? {
            let mut recovery = Terminal::new(CrosstermBackend::new(io::stdout()))?;
            return super::recovery::show(&model, &mut recovery, &stop);
        }
        if let Some(event) = pending.take() {
            if !read_input(event, &mut model, repo, drawn, session.observing())? {
                break;
            }
            dirty = true;
        }
        if Instant::now() >= refresh {
            model.refresh(repo, inputs.bindings.as_deref());
            refresh = Instant::now() + Duration::from_secs(1);
            dirty = true;
        }
        if dirty {
            redraw(&mut screen, session, &mut model, &mut drawn)?;
            dirty = false;
        }
        if event::poll(Duration::from_millis(100))? {
            // Poll the owner again before dispatching a key that may save or discard text.
            pending = Some(event::read()?);
        }
    }
    Ok(())
}

fn redraw(
    screen: &mut Terminal<CrosstermBackend<io::Stdout>>,
    session: &crate::start::Session,
    model: &mut model::Model,
    drawn: &mut Option<(u16, u16)>,
) -> Result<()> {
    let (w, h) = terminal::size()?;
    let area = view::dashboard_area(w, h, session.observing());
    if *drawn != Some((area.width, area.height)) {
        screen.resize(area)?;
    }
    draw_footer(session, w, h, area.height)?;
    screen.draw(|frame| draw(frame, model, drawn))?;
    Ok(())
}

fn draw_footer(session: &crate::start::Session, w: u16, h: u16, top: u16) -> Result<()> {
    for (offset, line) in session.footer(w, h - top).iter().enumerate() {
        let hint: String = line.chars().take(w.into()).collect();
        execute!(
            io::stdout(),
            MoveTo(0, top + offset as u16),
            Print(format!("{hint:<width$}", width = usize::from(w))),
        )?;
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
    observing: bool,
) -> Result<bool> {
    let (width, height) = terminal::size()?;
    let area = view::dashboard_area(width, height, observing);
    let size = (area.width, area.height);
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
