use super::terminal;
use crate::local::Repository;
use anyhow::Result;
use std::path::PathBuf;

const HELP: &str = r#"Browse the track
  t       Choose a track        i       Read the full goal
  ↑/↓     Select                Enter   Open
  Esc     Go back               q       Quit outside the editor

Check tasks
  f       Browse Finished       Enter   Read saved evidence
  1–9     Open a task           Enter   Show its details

  Check send    Inspect delivery before resending.
  Review        Check the pending notice.
  NEEDS INPUT   Read the question. Reply in Orchestrator chat.

  Tasks follow the track selected by `weaver record`.
  Browsing leaves tasks and reminders unchanged.
  Worker activity can outrank a timer. Details show both.
  A finished worker does not close the task.

Review Goals & Plan
  m       Open Goals & Plan. Press again for milestones.
  Enter   Write to Orchestrator. Press again to send.
  Esc     Keep the draft until you quit.
  ←/→     Compare versions      h       Show history
  r       Revise                a       Review, then y to confirm

  Feedback stays queued without an adapter.
  See `weaver discuss --help` for adapter instructions.
  Linked worktrees share agreements. Publish through Git review.
  Agreeing to wording grants no permission to act.

Optional: show titles and Herdr activity
  Pass --bindings FILE (private JSON, up to 64 KiB).
  Keep it outside the checkout. Use the canonical Git common
  directory and the exact track.

  {
    "repository": "/example/project/.git",
    "track": "weaver",
    "titles": {"restart": "Verify restart"},
    "tasks": [
      {"task": "restart", "pane": "p1",
       "terminal": "t1", "session": "s1"}
    ]
  }

  For titles alone, use "tasks": []. Pin up to 16 tasks.
  Use distinct tasks, panes and sessions. Copy exact pane,
  terminal and Pi session values from trusted Herdr metadata.
  Add "ops" without "task". Shared pins must match exactly.
  "session_kind" defaults to "id". For "path", supply the
  exact absolute .jsonl path. Only matches show activity.
  Hints do not prove delivery. Look up panes manually."#;

/// Options for the interactive track viewer.
#[derive(clap::Args)]
#[command(after_long_help = HELP)]
pub(crate) struct Live {
    /// Private JSON file with task titles and optional Herdr pins.
    #[arg(long, value_name = "FILE")]
    bindings: Option<PathBuf>,
}

impl Live {
    /// Open the selected track or browse the checkout’s plans.
    pub(crate) fn run(self, repo: &Repository) -> Result<()> {
        terminal::run(repo, self.bindings.as_deref())
    }
}
