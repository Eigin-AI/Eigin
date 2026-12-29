//! Read-only terminal client for the repository's tracks and local tasks.
mod direction;
mod model;
mod observe;
mod plan;
mod view;
mod workers;

use crate::local::Repository;
use anyhow::{Result, ensure};
use crossterm::{
    cursor::Show,
    event::{
        self, DisableBracketedPaste, EnableBracketedPaste, Event, KeyCode, KeyEventKind,
        KeyModifiers,
    },
    execute,
    terminal::{self, EnterAlternateScreen, LeaveAlternateScreen},
};
use std::{
    io::{self, IsTerminal},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(clap::Args)]
pub struct Live {
    /// Operator-owned JSON pins outside the checkout. Omit for local tasks only.
    #[arg(long)]
    bindings: Option<PathBuf>,
}

struct Restore;
impl Restore {
    fn enter() -> Result<Self> {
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

impl Live {
    pub fn run(self, repo: &Repository) -> Result<()> {
        ensure!(
            io::stdin().is_terminal() && io::stdout().is_terminal(),
            "weaver live requires an interactive terminal"
        );
        let stop = Arc::new(AtomicBool::new(false));
        for &signal in signal_hook::consts::TERM_SIGNALS {
            signal_hook::flag::register(signal, stop.clone())?;
        }
        let _restore = Restore::enter()?;
        let mut screen =
            ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(io::stdout()))?;
        let mut model = model::Model::default();
        let mut refresh = Instant::now();
        let mut dirty = true;
        let mut drawn = None;
        while !stop.load(Ordering::Relaxed) {
            if Instant::now() >= refresh {
                model.refresh(repo, self.bindings.as_deref());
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
}

fn draw(frame: &mut ratatui::Frame, model: &mut model::Model, drawn: &mut Option<(u16, u16)>) {
    let area = frame.area();
    let size = (area.width, area.height);
    if *drawn != Some(size) {
        model.direction.resized();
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
        return Ok(true);
    }
    Ok(handle_input(
        event,
        model,
        repo,
        view::too_small(size.0, size.1),
    ))
}

fn handle_input(event: Event, model: &mut model::Model, repo: &Repository, hidden: bool) -> bool {
    match event {
        Event::Paste(value) if !hidden && model.page == model::Page::Direction => {
            model.direction.paste(&value)
        }
        Event::Key(key) if key.kind == KeyEventKind::Release => (),
        Event::Key(key) if quits(key, model, hidden) => return false,
        Event::Key(key) if !hidden => dispatch(model, repo, key.code),
        _ => (),
    }
    true
}

fn quits(key: event::KeyEvent, model: &model::Model, hidden: bool) -> bool {
    match key.code {
        KeyCode::Char('c') => key.modifiers.contains(KeyModifiers::CONTROL),
        KeyCode::Char('q') => {
            hidden || model.page != model::Page::Direction || !model.direction.composing()
        }
        _ => false,
    }
}

fn dispatch(model: &mut model::Model, repo: &Repository, key: KeyCode) {
    if model.page == model::Page::Direction {
        if let Some(page) = model.direction.key(repo, key) {
            model.open(page);
        }
        return;
    }
    model.key(key);
    if model.page == model::Page::Direction {
        model.direction.refresh(repo);
    }
}

#[cfg(test)]
mod tests;
