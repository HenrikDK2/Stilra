"""Put shared script helpers and wm-bench modules on sys.path.

Import first in a bench entry script (`import bench_paths`), before any helper from
`scripts/lib`, `scripts/flows` or `packages/tools/wm/wm-bench/src`.
"""

from pathlib import Path
import sys

SCRIPTS = Path(__file__).resolve().parents[1]
SEARCH_DIRECTORIES = (
    SCRIPTS / "lib",
    SCRIPTS / "flows",
    SCRIPTS.parent / "packages/tools/wm/wm-bench/src",
)

for directory in SEARCH_DIRECTORIES:
    sys.path.insert(0, str(directory))
