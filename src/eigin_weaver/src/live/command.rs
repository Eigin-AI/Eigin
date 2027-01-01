use crate::local::Repository;
use anyhow::Result;
use std::path::PathBuf;

pub(crate) const HELP: &str = r#"Use saved progress.json, bindings.json and heartbeat.json from --print-dir.
File options override this dashboard only.

Browse the track
  t       Choose a track        g       Read the full goal
  ↑/↓     Select or scroll      →/Enter Open a track or item
  ↑       Goals & Plan above the first task. ← goes back.
  Esc     Go back               q       Quit outside the editor

Private feedback
  o       Outbox from Tasks     n       Compose or resume
  Enter   Review                y       Queue locally
  Esc     Edit or keep the draft until you quit
  Manual pickup with weaver outbox pending, read and ack.
  No wake, approval or task change.

Check tasks
  i       Open Inbox on Tasks   Enter   Read a question
  i       Open the matching question from task details
  o       Open task             r       Reply to a question
  Enter   Save locally          Esc     Keep draft until quit
  d       Read drafts from Inbox. Use ←/→ to switch drafts.
  Read saved answers with `weaver reply pending`.
  Only `reply ack` records a local receipt. No permission.
  f       Browse Finished       Enter   Read saved evidence
  ↑/↓     Select a task         →/Enter Open details
  1–9     Open by number        ←/Esc   Back from details

  Check send    Inspect delivery before resending.
  Review        Check the pending notice.
  NEEDS INPUT   Open Inbox to reply or find the Orchestrator.

  --heartbeat FILE shows wake owner and health on Tasks.
  Native recordings never send. Older samples lack an owner.
  Missing or stale observations never count as idle.
  Tasks follow the track selected by `weaver record`.
  Browsing leaves tasks and reminders unchanged.
  Worker activity can outrank a timer. Details show both.
  A finished worker does not close the task.

Review Goals & Plan
  →       Read Goal, Constraints, Strategy and Milestones.
  f       Give feedback on the open section via Outbox.
          Esc keeps its draft until quit. Return with f.
  m       Open discussion. Press again for milestones.
  With --progress FILE, compare a local overlay with
  .weaver/tracks/weaver/progress.json at local HEAD.
  Without an overlay, use that committed plan if available.
  s previews the proposed strategy. c shows the checkpoint
  on Milestones. Comparison excludes local duty state.
  m opens proposed milestones. Enter opens linked tasks,
  then their evidence. p opens Markdown in discussion.
  On Milestones, r refreshes the checkpoint and any overlay.
  Failed refreshes keep the last valid plan.
  Only local duties supply status.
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
pub(crate) struct Inputs {
    /// Private JSON file with task titles and optional Herdr pins.
    #[arg(long, value_name = "FILE")]
    pub(super) bindings: Option<PathBuf>,
    /// Read private, short-lived Weaver track activity from the supervised watcher.
    #[arg(long, value_name = "FILE")]
    pub(super) heartbeat: Option<PathBuf>,
    /// Preview proposed Weaver milestones and task links from local JSON (64 KiB).
    #[arg(long, value_name = "FILE")]
    pub(super) progress: Option<PathBuf>,
}

impl Inputs {
    /// A missing default is optional. Explicit paths always reach their reader.
    pub(crate) fn resolve(mut self, repo: &Repository) -> Result<Self> {
        let dir = repo.dashboard_dir()?;
        for (input, name) in [
            (&mut self.progress, "progress.json"),
            (&mut self.bindings, "bindings.json"),
            (&mut self.heartbeat, "heartbeat.json"),
        ] {
            if input.is_none() {
                let path = dir.join(name);
                match path.symlink_metadata() {
                    Ok(_) => *input = Some(path),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                    Err(e) => return Err(e.into()),
                }
            }
        }
        Ok(self)
    }
}
