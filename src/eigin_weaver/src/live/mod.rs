//! Read-only terminal client for the repository's tracks and local tasks.
mod model;
mod observe;
mod plan;
mod view;
mod workers;

use crate::local::Repository;
use anyhow::{Result, ensure};
use crossterm::{
    cursor::Show,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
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
        execute!(io::stdout(), EnterAlternateScreen)?;
        Ok(guard)
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        let _ = execute!(io::stdout(), Show, LeaveAlternateScreen);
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
        while !stop.load(Ordering::Relaxed) {
            if Instant::now() >= refresh {
                model.refresh(repo, self.bindings.as_deref());
                refresh = Instant::now() + Duration::from_secs(1);
                dirty = true;
            }
            if dirty {
                screen.draw(|frame| view::draw(frame, &mut model))?;
                dirty = false;
            }
            if !event::poll(Duration::from_millis(100))? {
                continue;
            }
            if !handle(event::read()?, &mut model) {
                break;
            }
            dirty = true;
        }
        Ok(())
    }
}

fn handle(event: Event, model: &mut model::Model) -> bool {
    if let Event::Key(key) = event
        && key.kind != KeyEventKind::Release
    {
        let interrupt =
            key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL);
        if interrupt || key.code == KeyCode::Char('q') {
            return false;
        }
        model.key(key.code);
    }
    true
}

#[cfg(test)]
mod tests;
