#!/usr/bin/env bash
# Fetch with the runner's checkout credentials; only a validated SHA enters Docker.
set -euo pipefail
selector=${1:?Expected linux or ios selector}
case "$selector" in
    linux|ios) ;;
    *) echo "Unknown test selector: $selector" >&2; exit 2 ;;
esac
source .buildkite/scripts/linux-images.sh
pipeline=$(mktemp)
trap 'rm -f "$pipeline"' EXIT
docker run --rm --volume "$PWD:/work:ro" --workdir /work \
    --env BUILDKITE_BRANCH --env PYTHONDONTWRITEBYTECODE=1 \
    "$RUST_IMAGE" python3 .buildkite/scripts/select-"$selector"-tests.py "${@:2}" > "$pipeline"
buildkite-agent pipeline upload "$pipeline"
