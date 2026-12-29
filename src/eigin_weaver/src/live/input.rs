use super::model;
use crate::local::Repository;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};

pub(super) fn handle(
    event: Event,
    model: &mut model::Model,
    repo: &Repository,
    hidden: bool,
) -> bool {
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
