"""The ctx index: per-file facts kept fresh against the working tree, cached by blob SHA.

Layout under `<root>/.target/ctx/`:
- `state.mx`: {path: [blob sha, mtime_ns, size]} plus {path: facts} for the current tree.
- `blobs/<sha[:2]>.mx`: content-addressed facts cache; survives branch switches and lets the
  benchmark index historical trees without re-parsing unchanged blobs.
- `cochange.mx`: git co-change counts, keyed by HEAD and extended incrementally.

Freshness is exact: every query lists files (`git ls-files -co --exclude-standard`), stats them,
and re-hashes any whose (mtime, size) moved; facts are recomputed only when the blob SHA
changed. Untracked, non-ignored files are indexed too, so a new file is visible immediately.
"""

import hashlib
import marshal
import os
from pathlib import Path
import subprocess

from ctx_parse import VERSION, facts, indexable
from ctx_store import View, derive

STATE = "state.mx"


def git(root, *args, text=True):
    result = subprocess.run(["git", *args], cwd=root, capture_output=True, text=text, check=False)
    return result.stdout


def blob_sha(data):
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()


def load(path, default):
    try:
        with open(path, "rb") as stream:
            value = marshal.loads(stream.read())
    except (OSError, EOFError, ValueError, TypeError):
        return default

    return value if isinstance(value, dict) and value.get("v") == VERSION else default


def save(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(".tmp%d" % os.getpid())

    with open(temporary, "wb") as stream:
        marshal.dump(value, stream)

    os.replace(temporary, path)


class BlobCache:
    """Facts by blob SHA, sharded by the first two hex digits; shards load on demand."""

    def __init__(self, directory):
        self.directory = directory
        self.shards = {}
        self.dirty = set()

    def shard(self, sha):
        key = sha[:2]

        if key not in self.shards:
            self.shards[key] = load(self.directory / f"{key}.mx", {"v": VERSION, "b": {}})["b"]

        return key, self.shards[key]

    def get(self, sha):
        return self.shard(sha)[1].get(sha)

    def put(self, sha, value):
        key, shard = self.shard(sha)
        shard[sha] = value
        self.dirty.add(key)

    def flush(self):
        for key in sorted(self.dirty):
            save(self.directory / f"{key}.mx", {"v": VERSION, "b": self.shards[key]})

        self.dirty.clear()


def parse_job(job):
    path, data = job
    return facts(path, data.decode("utf-8", "replace"))


def parse_many(jobs):
    """Facts for [(path, bytes)], in parallel when there are many."""
    if len(jobs) < 64:
        return [parse_job(job) for job in jobs]

    from concurrent.futures import ProcessPoolExecutor

    with ProcessPoolExecutor(max_workers=min(8, os.cpu_count() or 1)) as pool:
        return list(pool.map(parse_job, jobs, chunksize=16))


def listed(root):
    out = git(root, "ls-files", "-z", "-co", "--exclude-standard")
    return sorted({path for path in out.split("\0") if path and indexable(path)})


class Index:
    """A fresh View plus lazy full facts; `stats` says what the refresh did."""

    def __init__(self, root, view, facts_loader, stats):
        self.root = Path(root)
        self.view = view
        view.root = self.root
        self._facts = None
        self._loader = facts_loader
        self.stats = stats

    @property
    def facts(self):
        if self._facts is None:
            self._facts = self._loader()

        return self._facts


def refresh(root, cache, files):
    """Stat every listed file; returns (new file table, [(path, sha, bytes)] changed, rehashed)."""
    table, changed, rehashed = {}, [], 0

    for path in listed(root):
        try:
            info = os.stat(f"{root}/{path}")
        except OSError:
            continue

        old = files.get(path)

        if old and old[1] == info.st_mtime_ns and old[2] == info.st_size:
            table[path] = old
            continue

        data = (root / path).read_bytes()
        rehashed += 1
        table[path] = [blob_sha(data), info.st_mtime_ns, info.st_size]

        if not old or old[0] != table[path][0]:
            changed.append((path, table[path][0], data))

    return table, changed, rehashed


def ensure(root):
    """Load the index for ROOT's working tree, refreshing every stale entry; returns Index."""
    root = Path(root)
    cache = root / ".target/ctx"
    state = load(cache / STATE, {"v": VERSION, "files": {}})
    table, changed, rehashed = refresh(root, cache, state["files"])
    gone = set(state["files"]) - set(table)
    query_path = cache / "query.mx"
    stats = {"parsed": 0, "changed": len(changed), "rehashed": rehashed, "removed": len(gone)}

    if not changed and not gone and query_path.exists():
        data = load(query_path, None)

        if data is not None:
            if rehashed:
                save(cache / STATE, {"v": VERSION, "files": table})

            loader = lambda: load(cache / "facts.mx", {"facts": {}})["facts"]  # noqa: E731
            return Index(root, View(data), loader, stats)

    facts = load(cache / "facts.mx", {"facts": {}})["facts"]
    blobs = BlobCache(cache / "blobs")
    todo = []

    for path, sha, data in changed:
        cached = blobs.get(sha)

        if cached is None:
            todo.append((path, sha, data))
        else:
            facts[path] = cached

    for (path, sha, _), fact in zip(todo, parse_many([(p, d) for p, _, d in todo])):
        facts[path] = fact
        blobs.put(sha, fact)

    for path in set(facts) - set(table):
        del facts[path]

    missing = [(p, table[p][0], (root / p).read_bytes()) for p in table if p not in facts]

    for (path, sha, _), fact in zip(missing, parse_many([(p, d) for p, _, d in missing])):
        facts[path] = fact
        blobs.put(sha, fact)

    stats["parsed"] = len(todo) + len(missing)
    data = derive(facts)
    data["v"] = VERSION
    blobs.flush()
    save(cache / "facts.mx", {"v": VERSION, "facts": facts})
    save(query_path, data)
    save(cache / STATE, {"v": VERSION, "files": table})

    return Index(root, View(data), lambda: facts, stats)


def tree_files(root, treeish):
    """{path: blob sha} of indexable files in a git tree."""
    out = git(root, "ls-tree", "-r", "-z", treeish)
    found = {}

    for entry in out.split("\0"):
        if not entry:
            continue

        meta, path = entry.split("\t", 1)
        mode, kind, sha = meta.split()

        if kind == "blob" and mode != "120000" and indexable(path):
            found[path] = sha

    return found


def blob_facts(root, wanted, blobs):
    """Facts for {path: sha}, from the blob cache or `git cat-file --batch`; returns dict."""
    result, missing = {}, []

    for path, sha in wanted.items():
        cached = blobs.get(sha)

        if cached is None:
            missing.append((path, sha))
        else:
            result[path] = cached

    if missing:
        request = "".join(sha + "\n" for _, sha in missing).encode()
        out = subprocess.run(
            ["git", "cat-file", "--batch"], cwd=root, input=request, capture_output=True, check=True
        ).stdout
        jobs, at = [], 0

        for path, sha in missing:
            header_end = out.index(b"\n", at)
            size = int(out[at:header_end].split()[2])
            jobs.append((path, out[header_end + 1 : header_end + 1 + size]))
            at = header_end + 1 + size + 1

        for (path, sha), fact in zip(missing, parse_many(jobs)):
            blobs.put(sha, fact)
            result[path] = fact

    return result
