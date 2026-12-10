"""Print space-separated check IDs for the approved MR revision."""

import os
import sys

from ci_selection import selected
from mr_diff import changed_paths

checks = selected(changed_paths(os.environ))
for check, reason in checks.items():
    print(f'{check}: {reason}', file=sys.stderr)
print(' '.join(sorted(checks)))
