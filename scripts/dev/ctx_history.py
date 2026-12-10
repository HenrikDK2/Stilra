"""Git co-change statistics for ctx ranking: which files change together, and how recently.

`CoChange.add(files)` folds one commit in; commits touching more than `WIDE` indexable files
(sweeping renames, formatting) are counted for churn but not paired. `ensure(root)` keeps a
cache keyed by HEAD under `.target/ctx/cochange.mx` and extends it with `old..HEAD` when HEAD
moved forward; any other move rebuilds it (about a second for 3k commits).
"""

from collections import deque
import subprocess

from ctx_index import git, load, save
from ctx_parse import VERSION, indexable

WIDE = 30
WINDOW = 200
NEIGHBOURS = 40


class CoChange:
    def __init__(self, data=None):
        data = data or {}
        self.count = data.get("count", {})
        self.pairs = data.get("pairs", {})
        self.window = deque(data.get("window", []), maxlen=WINDOW)
        self.head = data.get("head")

    def add(self, files):
        files = sorted({f for f in files if indexable(f)})
        self.window.append(files)

        for path in files:
            self.count[path] = self.count.get(path, 0) + 1

        if len(files) > WIDE:
            return

        for path in files:
            row = self.pairs.setdefault(path, {})

            for other in files:
                if other != path:
                    row[other] = row.get(other, 0) + 1

    def recent(self):
        counts = {}

        for files in self.window:
            for path in files:
                counts[path] = counts.get(path, 0) + 1

        return counts

    def neighbours(self, path, limit=NEIGHBOURS):
        """[(other, confidence)] with confidence = together / changes of PATH."""
        row = self.pairs.get(path, {})
        total = max(1, self.count.get(path, 1))
        ranked = sorted(row.items(), key=lambda kv: (-kv[1], kv[0]))[:limit]

        return [(other, together / total) for other, together in ranked]

    def dump(self):
        return {
            "v": VERSION,
            "head": self.head,
            "count": self.count,
            "pairs": self.pairs,
            "window": list(self.window),
        }


def commits(root, revision_range):
    """[[files]] of non-merge commits in REVISION_RANGE, oldest first."""
    out = git(
        root, "log", "--no-merges", "--no-renames", "--format=%x01", "--name-only", revision_range
    )
    found = []

    for block in out.split("\x01")[1:]:
        found.append([line for line in block.splitlines() if line.strip()])

    return found[::-1]


def ensure(root):
    path = root / ".target/ctx/cochange.mx"
    head = git(root, "rev-parse", "HEAD").strip()
    data = load(path, None)
    history = CoChange(data)

    if history.head == head:
        return history

    ancestor = ["git", "merge-base", "--is-ancestor", str(history.head), head]

    if (
        history.head
        and subprocess.run(ancestor, cwd=root, capture_output=True, check=False).returncode == 0
    ):
        added = commits(root, f"{history.head}..{head}")
    else:
        history, added = CoChange(), commits(root, head)

    for files in added:
        history.add(files)

    history.head = head
    save(path, history.dump())

    return history
