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
is required. `weaver live` remains an independent viewer with its existing options.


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
