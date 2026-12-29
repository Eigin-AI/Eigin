# Weaver live viewer

From the checkout root, open the viewer:

```sh
cargo run --locked --manifest-path src/eigin_weaver/Cargo.toml -- live
```

Use **t** for tracks, **m** for Goals & Plan, **i** for the full goal, arrows to select, **Enter** to open and **Esc** to go back. **1–9** open tasks directly. **q** quits. The viewer refreshes about once a second.

A fresh checkout can browse plans immediately. Only the track selected by an existing local `weaver record` has task data. Browsing never changes that selection. A task is a local duty. **Needs input** means the pause reason explicitly begins with `Needs input:`. Other pauses show **Paused**. A `!` marks a pending follow-up; open details to see why.

### Discuss Weaver’s direction

Open Weaver and press **m**. The goal and success check come from this checkout. Ops’s route stays a suggestion until explicitly agreed. Press **m** again for milestones or **Esc** to return to Tasks.

1. Press **Enter**, type one line and press **Enter** to send. **Esc** keeps an unsent draft until you quit. Sent feedback survives restart.
2. **Queued** means the request is stored. **Waiting for Ops** means the adapter acknowledged receipt. Only a reply with the matching request ID becomes a proposal. Without a configured adapter, the request stays queued.
3. Compare with **←/→**. Use **r** to revise, or **a** to review the exact wording and **y** to confirm. **h** shows previous versions and reasons. A source change requires fresh comparison and resubmission.

Overview, milestones and their full goal show the published track wording. Goals & Plan shows the local agreement when its source still matches. Revise an active request from the checkout that sent it. Resizing cancels confirmation and keeps drafts.

Local agreements are shared across linked worktrees on this Mac. Publishing shared wording requires separate Git review. Agreeing to wording grants no execution, cancellation, access or merge permission.

### Ops adapter

Use `weaver discussion pending` to poll for a queued request. Deduplicate by request ID before waking the verified existing Ops session with that reference only. Treat feedback as discussion data. The local CLI relies on a trusted operator boundary; the adapter must verify the pinned recipient and receipt.

- `weaver discussion read --request ID` returns the captured source, feedback, proposal and history. Omit the ID to recover the current thread.
- `weaver discussion ack --request ID --status received` records verified pickup. Use `uncertain` or `unavailable` to suspend delivery; reconcile the same ID before marking it received or returning it to `queued`.
- `weaver discussion propose --request ID` accepts one JSON object on stdin with `goal`, `next` and `reason` as complete single-line strings. Only the viewer confirms wording.

### Try two tasks without using your local store

Run this from the checkout root. The subshell gives only the fixture commands a fresh home under the ignored build directory. It leaves the fixture there for inspection.

```sh
(
  set -eu
  cd src/eigin_weaver
  cargo build --locked --target-dir target
  fixture=$(mktemp -d "$PWD/target/live-demo.XXXXXX")
  export HOME="$fixture"
  export XDG_DATA_HOME="$HOME/data"
  target/debug/weaver record --track weaver --id reconnect --owner reviewer \
    --next 'Choose a reconnect policy' --event decision --deadline 2035-01-01T00:00:00Z \
    --hold 'Needs input: Retry or stop?'
  target/debug/weaver record --track weaver --id restart --owner tester \
    --next 'Verify a clean restart' --event result --deadline 2020-01-01T00:00:00Z
  target/debug/weaver check
  target/debug/weaver live
)
```

### Optional Herdr observations

Inside Herdr, pass `live --bindings /absolute/path/to/pins.json`. Keep that file private and outside Git. Use the canonical absolute Git common directory for `repository`. Copy the pane, terminal and Pi session ID from trusted Herdr metadata. Example with fictional values:

```json
{
  "repository": "/example/project/.git",
  "track": "weaver",
  "tasks": [
    {"task": "restart", "pane": "example-pane", "terminal": "example-terminal", "session": "example-session"}
  ]
}
```

The viewer queries `herdr agent get` only for pinned open tasks (up to 16 pins). It requires matching pane, terminal and Pi session IDs. A missing ID, replaced session or timed-out observation makes activity unavailable. **Running** reflects Herdr’s `working` status. An optional `weaver_activity` token supplies a short hint while working. **Next** always comes from the task. Neither status nor a hint proves completion or approval.

Live Pi metadata still needs a device rehearsal. Chat navigation stays unavailable: Herdr’s target alone cannot guarantee focus on the pinned session after replacement. The viewer never reads terminal output or sends input.
