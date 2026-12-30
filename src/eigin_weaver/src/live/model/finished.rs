//! Keep the result being read independent of the active task selection.
use eigin_weaver::Duty;

#[derive(Default)]
pub(in crate::live) struct Finished {
    pub items: Vec<Duty>,
    pub selected: usize,
}

impl Finished {
    pub fn current(&self) -> Option<&Duty> {
        self.items.get(self.selected)
    }

    // Snapshot order is the only saved order. Revisions are local to a task.
    pub fn replace(&mut self, items: Vec<Duty>) -> bool {
        let position = self
            .current()
            .and_then(|old| items.iter().position(|item| item.id == old.id));
        self.items = items;
        self.selected = position.unwrap_or(0);
        position.is_some()
    }
}
