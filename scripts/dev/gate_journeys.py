"""Journey selection hook for `just gate --changed`.

`journey_cases(changes)` returns the journey cases a change needs, `[]` for none, or None
for the full suite. W-J replaces the body with the surface-map lookup (changed path ->
case via `scripts/checks/check-journey.py`); until then only changes that cannot reach a
running desktop skip journeys and everything else runs the full suite.
"""

from pathlib import PurePath

# Paths that never affect a running desktop: documentation and agent notes.
INERT_TOP = {"docs", ".agents", ".claude"}


def inert(path):
    path = PurePath(path)

    return path.parts[0] in INERT_TOP or path.suffix == ".md"


def journey_cases(changes):
    if changes is not None and all(inert(path) for path in changes):
        return []

    return None
