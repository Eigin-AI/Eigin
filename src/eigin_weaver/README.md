# Weaver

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
