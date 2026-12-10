#!/usr/bin/env bash
# Select once for the exact MR head before uploading any suite jobs.
set -euo pipefail
source .buildkite/scripts/linux-images.sh
export MR_DIFF_TARGET=''
if [[ ${BUILDKITE_PULL_REQUEST:-false} != false && -n ${BUILDKITE_PULL_REQUEST:-} ]]; then
    base=${BUILDKITE_PULL_REQUEST_BASE_BRANCH:-}
    if [[ -n $base ]] && git check-ref-format "refs/heads/$base" && \
        git fetch --no-tags origin "refs/heads/$base"; then
        MR_DIFF_TARGET=$(git rev-parse --verify 'FETCH_HEAD^{commit}')
    else
        echo 'Target fetch unavailable; tests will be required.' >&2
    fi
    checks=$(docker run --rm --volume "$PWD:/work:ro" --workdir /work \
        --env MR_DIFF_TARGET --env BUILDKITE_COMMIT --env BUILDKITE_PULL_REQUEST \
        --env PYTHONDONTWRITEBYTECODE=1 "$RUST_IMAGE" python3 .buildkite/scripts/plan-mr.py)
    export EIGIN_VERSIONS=no EIGIN_CI_TESTS=no EIGIN_LINUX=no EIGIN_IOS=no
    components=()
    for check in $checks; do
        case "$check" in
            versions) EIGIN_VERSIONS=yes;;
            ci-tests) EIGIN_CI_TESTS=yes;;
            ios) EIGIN_IOS=yes;;
            relay|postgres|sdk) EIGIN_LINUX=yes; components+=("$check");;
            *) echo "Unknown CI check: $check" >&2; exit 1;;
        esac
    done
    export EIGIN_COMPONENTS="${components[*]:-}"
fi
exec buildkite-agent pipeline upload .buildkite/pipeline.yml
