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
        Event::Paste(value) if !hidden => paste(model, &value),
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
        KeyCode::Char('q') if model.replies.editing.is_some() || model.outbox.editing() => false,
        KeyCode::Char('q') => {
            hidden || model.page != model::Page::Direction || !model.direction.composing()
        }
        _ => false,
    }
}

fn dispatch(model: &mut model::Model, repo: &Repository, key: KeyCode) {
    if model.outbox.active() {
        if let Some(receipt) = model.outbox.key(repo, key) {
            model.direction.feedback = Some(receipt);
        }
        return;
    }
    if model.page == model::Page::Direction {
        return direction(model, repo, key);
    }
    if model.reply_key(repo, key) {
        return;
    }
    browse(model, repo, key);
}

fn direction(model: &mut model::Model, repo: &Repository, key: KeyCode) {
    if key == KeyCode::Char('f')
        && let Some(section) = model.direction.feedback_section()
    {
        return model.outbox.feedback(repo, section);
    }
    if let Some(page) = model.direction.key(repo, key) {
        model.open(page);
    }
}

fn browse(model: &mut model::Model, repo: &Repository, key: KeyCode) {
    if let (KeyCode::Char('o'), model::Page::Overview, Some(track)) =
        (key, model.page, model.browsing.as_deref())
    {
        return model.outbox.open(repo, track);
    }
    model.key(key);
    if model.page == model::Page::Direction {
        model.direction.refresh(repo);
    }
}

fn paste(model: &mut model::Model, value: &str) {
    if model.outbox.active() {
        model.outbox.paste(value);
    } else if model.replies.editing.is_some() {
        model.replies.insert(value);
    } else if model.page == model::Page::Direction {
        model.direction.paste(value);
    }
}
