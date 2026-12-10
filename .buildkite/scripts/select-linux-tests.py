"""Select independent Linux checks; uncertain comparisons always run all checks."""

import json
import sys

from ci_selection import COMPONENTS


def make_pipeline(components):
    """Generate credential-free jobs with separate caches and concurrency limits."""
    labels = {"relay": "Relay tests", "postgres": "Relay Postgres integration", "sdk": "Rust SDK checks"}
    return {"steps": [
        {
            "label": f":rust: {labels[component]}",
            "key": f"linux-{component}",
            "agents": {"queue": "linux-small"},
            "timeout_in_minutes": 30,
            "concurrency": 2,
            "concurrency_group": f"eigin/linux-{component}",
            "cache": {
                "name": f"linux-{component}-rust-1-99-1-v1",
                "size": "20g",
                "paths": [f"/cache/eigin-linux-{component}"],
            },
            "command": f"bash .buildkite/scripts/run-linux-tests.sh {component}",
        }
        for component in sorted(components)
    ]}


def main():
    """Emit only pipeline JSON on stdout; upload errors remain build failures."""
    components = COMPONENTS if sys.argv[1:] == ['all'] else set(sys.argv[1:])
    if not components or not components <= COMPONENTS:
        raise ValueError(f'Invalid selected Linux checks: {components}')
    json.dump(make_pipeline(components), sys.stdout)
    print()


if __name__ == "__main__":
    main()
