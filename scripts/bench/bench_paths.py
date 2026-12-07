"""Put shared script helpers and wm-bench modules on sys.path.

Import first in a bench entry script (`import bench_paths`), before any helper from
`scripts/lib`, `scripts/fixtures` or `packages/wm/wm-bench/src`.
"""

from pathlib import Path
import sys

SCRIPTS = Path(__file__).resolve().parents[1]
SEARCH_DIRECTORIES = (
    SCRIPTS / "lib",
    SCRIPTS.parent / "libs/support/profile",
    SCRIPTS / "fixtures",
    SCRIPTS.parent / "packages/wm/wm-bench/src",
)

for directory in SEARCH_DIRECTORIES:
    sys.path.insert(0, str(directory))
