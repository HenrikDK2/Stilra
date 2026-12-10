"""Journey selection hook for `just gate --changed`.

`journey_cases(changes)` returns the journey cases a change needs, `[]` for none, or None
for the full suite, from the path map `scripts/journey/journey-paths.toml` (see
`scripts/journey/journey_paths.py`).
"""

import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "journey"))

import changed_cases  # noqa: E402
import journey_paths  # noqa: E402


def journey_cases(changes):
    if changes is None:
        return None

    chosen, reason = journey_paths.select(map(str, changes), changed_cases.case_names())
    count = "all" if chosen is None else len(chosen)
    print(f"gate --changed: journeys {count}; {reason}", file=sys.stderr)

    return chosen
