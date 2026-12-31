//! Replace the pinned proposal only on request, preserving selections by ID.
use super::{Browser, Plan, Preview, Repository, Screen};
use crate::live::direction::Direction;
use anyhow::Result;
use std::path::Path;

impl Direction {
    /// Remember the chosen filename so an atomic replacement can be reviewed in place.
    pub(in crate::live) fn open_progress(
        &mut self,
        repo: &Repository,
        path: Option<&Path>,
    ) -> Result<()> {
        let path = path.map(std::path::absolute).transpose()?;
        let overlay = path.as_deref().map(Plan::read).transpose()?;
        let (plan, preview) = Preview::read(repo, overlay);
        let Some(plan) = plan else {
            self.fallback = Some(preview.label);
            return Ok(());
        };
        self.progress = Some(Browser {
            milestone: focus(&plan),
            plan,
            path,
            preview,
            notice: None,
            screen: Screen::Home,
            task: 0,
            scroll: 0,
        });
        Ok(())
    }
}

fn focus(plan: &Plan) -> usize {
    plan.milestones
        .iter()
        .position(|m| m.id == plan.focus)
        .expect("validated milestone focus")
}

impl Browser {
    pub(super) fn reload(&mut self, repo: &Repository) {
        self.notice = Some(match self.path.as_deref().map(Plan::read).transpose() {
            Ok(plan) => self.apply(repo, plan),
            Err(error) if error.is::<rustix::io::Errno>() || error.is::<std::io::Error>() => {
                "Cannot read file · kept old view"
            }
            Err(_) => "Invalid file · kept old view",
        });
    }

    fn apply(&mut self, repo: &Repository, overlay: Option<Plan>) -> &'static str {
        let (plan, preview) = Preview::read(repo, overlay);
        let Some(mut plan) = plan else {
            self.preview = preview;
            return "Kept previous plan";
        };
        let Ok(snapshot) = repo.load() else {
            return "Tasks unavailable · kept view";
        };
        plan.refresh(snapshot.as_ref());
        let index = plan.milestones.iter().position(|m| m.id == self.item().id);
        let (milestone, task, message) = match index {
            Some(i) => {
                let (task, message) = self.find_task(&plan.milestones[i]);
                (i, task, message)
            }
            None => (focus(&plan), 0, "Milestone removed · focus shown"),
        };
        self.preview = preview;
        self.plan = plan;
        self.milestone = milestone;
        self.task = task;
        self.scroll = 0;
        message
    }

    fn find_task(&self, next: &super::Milestone) -> (usize, &'static str) {
        let Some(old) = self.item().tasks.get(self.task) else {
            return (next.tasks.len(), "Refreshed");
        };
        match next.tasks.iter().position(|task| task.id == old.id) {
            Some(i) => (i, "Refreshed"),
            None => (0, "Task removed · first item shown"),
        }
    }
}
