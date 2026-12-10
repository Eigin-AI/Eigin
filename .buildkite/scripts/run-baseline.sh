#!/usr/bin/env bash
# Run baseline suites with the same image and architecture on developer Macs and CI.
set -euo pipefail
source .buildkite/scripts/linux-images.sh
case "${1:-}" in
  versions) options=(--volume "$PWD:/work" --volume "${LINUX_CACHE_DIR:-/cache/eigin-versions}:/ci-cache"
                     --env CARGO_HOME=/ci-cache/cargo --env CARGO_TARGET_DIR=/ci-cache/target);;
  ci) options=(--volume "$PWD:/work:ro" --env PYTHONDONTWRITEBYTECODE=1);;
  *) exit 2;;
esac
docker run --rm --platform linux/amd64 --env CARGO_INCREMENTAL=0 \
    "${options[@]}" --workdir /work "$RUST_IMAGE" python3 ".buildkite/scripts/check-$1.py"
