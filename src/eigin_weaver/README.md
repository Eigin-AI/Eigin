# Weaver

## Start a foreground session

From a checkout, run `weaver start`. The dashboard says **Owner**.
In another terminal in the same or a linked worktree, run
`weaver start --headless`. It announces the existing owner, then prints
live attach, detach and stop events. Ctrl-C detaches this log view.
Press `q` outside an editor or Ctrl-C in the owner to stop the session.

Reverse the order to own the session in a terminal log:

1. Run `weaver start --headless` and leave it running.
2. Run `weaver start` in another terminal. **Attached** means quitting
   this dashboard leaves the owner running.
3. Press Ctrl-C in the owner. Views without unsent text exit.

If the owner stops or crashes while an attached dashboard has unsent
drafts, it stays open locally. Copy the text before leaving. Use ←/→ to
switch drafts and ↑/↓ to scroll. Ctrl-C discards the drafts and exits.
The stopped view is read-only. It never saves, sends or reconnects.

The owner stays in the foreground. If it dies, run either command again
to start fresh. There's no event replay or automatic takeover. Each dashboard
browses its own checkout. Separate clones have separate owners. No agent
is required.

## Observe the configured Weaver roster

Start the owner with `weaver start --observe` or `weaver start --headless --observe`.
This allows the owner to read Herdr agent metadata and the six visible footer
lines of the pinned Orchestrator pane to check for drafts. Attached views
receive the current result and changes. They cannot enable observation.
Browsing and per-view metadata hints work independently.

Use the existing `bindings.json` under `weaver start --print-dir` (private
file, mode 0600; see `weaver start --help`). Only the default file supplies
observation pins. `--bindings` affects the dashboard alone. A valid nonempty roster starts
unattended. The owner fixes the Ops identity at startup. Changing that pin
requires a restart. File changes alone never confirm a new assignment.

For either owner mode, the operator or an already authorized Orchestrator can
confirm an assignment from a local checkout. Check the intended private JSON
independently. Supply its exact bytes on stdin, including whitespace. Keep the
receipt private and use it within 30 seconds; each preview replaces the last.

```sh
weaver coverage preview --workers < "$checked_mapping" | weaver coverage confirm
```

Use `--solo` instead of `--workers` only with the original Ops pin, an explicit
empty task list and no open worker duties. A worker reporting `done` awaits
review. Record the disposition separately. Rearming retains the worker;
completion requires confirming the remaining set. The latest disposition must
match the tracked revision. Missing history stops verification.

The local account is the trust boundary. The receipt checks freshness, not
operator identity. Neither command grants permission or enrolls anyone.
Confirmations and elapsed time expire with the owner. If unavailable, check:

- **Bindings and roster:** use the canonical Git common directory,
  the selected track, the original `ops` pin and distinct workers. Pin open duties
  only and cover every open non-Ops duty.
- **Track state:** select the Weaver track and check the owner's local tasks.
- **Herdr and pins:** check the original Pi sessions, terminals and panes.
  Ops must be in the main checkout. Workers can use linked checkouts.
  Missing or ambiguous identities stop credit.

`idle verified 60s+` means consecutive observations of this roster. A focused
blank editor qualifies. A draft, pending permission, local blocker, uncertain
delivery, missing sample, focus change or restart breaks continuity. A binding
cannot establish whether an assignment was omitted outside Weaver.

Native observation never sends or writes a delivery ledger. It cannot certify
external delivery history, transfer sender ownership or authorize a wake.

## Recover displayed worker reviews in a new task store

Opt in only on the **first** `weaver record` by adding `--recover-reviews`.
This creates a private v4 snapshot. Existing stores reject the flag. Older
clients cannot read v4. Do not downgrade it or use an independent sender
that can ignore these reviews. Before live use, verify exclusive sender
control and a compatible fallback that preserves outstanding reviews.

1. Configure the roster above. Start the owner with
   `weaver start --headless --observe --record-reviews`. Attached views cannot
   enable recording. `--observe` alone can restore reviews but never saves one.
2. The owner saves a verified `working` → `done` transition before showing a
   review. A receipt means the worker reported a finish. Check the actual result
   separately. Idle and restarts preserve the receipt, never elapsed idle time.
3. Run `weaver status` for the duty ID, revision, receipt and any saved notice.
   After inspection, use `weaver disposition --id ID --revision N --receipt TOKEN
   --evidence REASON complete` or the usual `wait` outcome. Add `--also-notice`
   before the outcome only when settling a saved notice too. Resolve the review
   before placing that duty on hold. After rearming, a continuing `done` cannot
   trigger another review without fresh work.

If the worker changed, a sample was missed, or the owner saw only `done`, verify
assignment history and inspect the original worker before resolving any receipt.
Use the normal exact event workflow only with independent evidence. A crash
before saving can lose an unseen finish. A restart cannot reconstruct a gap
known only to the old owner. After a missed sample, idle stays blocked for
that owner. Keep delivery stopped, verify the original assignments and any
missed work independently, then restart the owner with the checked roster.
Coverage confirmation alone does not clear a gap.

## Open the working track

Run `weaver start` from any linked worktree. The first interactive launch
creates an empty private workspace if needed. Linked worktrees share the
same user's saved plan, tasks and configuration. Git supplies a reviewed
checkpoint for comparison or a fallback when no local plan exists. It never
replaces local edits. No checkpoint is required to read a saved plan.

### One-time setup for existing files

Run `weaver start --print-dir` to create and locate the repository's private
workspace without opening a session. Leave existing files in place. If a
destination already exists, compare the files before making any change.

- Copy the working plan to `progress.json`. Open Goals & Plan to read the
  goal, constraints, strategy and milestones.
- Copy private task titles and participant pins to `bindings.json`.
  See `weaver start --help` for the format. Only matching sessions show activity.
- Point the heartbeat writer at `heartbeat.json` in that directory. A copied
  sample expires. Missing or stale observations never mean idle.

Keep private files readable only by you. Restart after adding files.
`--progress FILE`, `--bindings FILE` and `--heartbeat FILE` override individual
inputs for this terminal only. An invalid plan fails that view. Fix the file
or supply an override. Headless sessions accept none of these options.


## Rehearse a check-in

Run the whole block from the Eigin repository root with Bash, Git and Cargo (Rust 2024 edition). It builds Weaver, then runs every CLI call in a throwaway Git repository with a private home and XDG directories. The temporary directory is removed on exit.

```bash
(
  set -eu
  tmp=$(mktemp -d)
  trap 'rm -rf "$tmp"' EXIT
  tmp=$(cd "$tmp" && pwd -P)
  cargo build --locked --manifest-path src/eigin_weaver/Cargo.toml --target-dir "$tmp/build"

  env -i PATH="$PATH" HOME="$tmp" GIT_CONFIG_NOSYSTEM=1 \
    XDG_DATA_HOME="$tmp/data" XDG_CACHE_HOME="$tmp/cache" XDG_CONFIG_HOME="$tmp/config" \
    bash -eu <<'REHEARSAL'
w="$HOME/build/debug/weaver"
mkdir "$HOME/repo"
cd "$HOME/repo"
git init -q
mkdir -p .weaver/tracks/demo
printf '%s\n' '---' 'archived: false' 'milestones: [review]' '---' '# Demo' > .weaver/tracks/demo/README.md

"$w" record --track demo --id review --owner Ops --next 'Review the draft' \
  --event 'Draft ready' --deadline 2020-01-02T03:04:05Z --attempts 2

# The event arrives one second before the deadline while Ops is busy.
event='review:1:Draft ready'
"$w" check --at 2020-01-02T03:04:04Z --ops busy --event "$event"
"$w" status

# Two idle checks compete at the deadline. Replay the event afterwards.
due=2020-01-02T03:04:05Z
"$w" check --at "$due" --ops idle & a=$!
"$w" check --at "$due" --ops idle & b=$!
wait "$a"
wait "$b"
"$w" check --at "$due" --ops idle --event "$event"
"$w" status

# Close revision 1 explicitly, then check again.
"$w" disposition --id review --revision 1 --evidence 'Draft inspected' complete
"$w" check --at 2020-01-02T03:04:06Z --ops idle
"$w" status
REHEARSAL
)
```

`check --at` uses the supplied time. `status` uses the current time, so the 2020 deadline appears as `State: overdue` until completion.

- **Busy:** `Pending: review` appears. Both attempts remain.
- **Idle:** the two processes print `Reminder: review` once between them. Replay prints nothing. Status still shows `Pending: Event` and `Attempts: 1`.
- **Complete:** the next check stays silent. Status shows `State: complete` and the evidence.

A reminder is a local record and a line of CLI output. It sends no prompt and authorizes no work. Reading status leaves the notice pending until Ops records a disposition.
