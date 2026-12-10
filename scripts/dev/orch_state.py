"""Structured lead project state: tasks (a DAG), facts and decisions with provenance.

    scripts/dev/state get task:ID | fact:KEY
    scripts/dev/state set ID field=value...        (deps=A,B  notify=PI  merge=auto|review)
    scripts/dev/state fact KEY TEXT [--source PATH[@COMMIT]] [--decision]
    scripts/dev/state query [--status S] [--ready] [--stale]
    scripts/dev/state check                         (invalidate facts whose cited blob changed)
    scripts/dev/state view [--handoff]              (tier-0 index; --handoff rewrites ## Workers)

Files under `.target/lead/state/`: `tasks.json`, `facts.json` (current values) and
`events.jsonl` (append-only history: every change with its old value, so each value is versioned).
A fact cites a file blob (`git rev-parse COMMIT:PATH`); `check` marks it stale when the blob at
HEAD differs. The view is a pure function of the two JSON files: byte-stable, no clock.
Task fields: status, owner (session id), branch, base, deps, notify (task ids told on done),
merge (review: digest asks the lead; auto: the orchestrator queues it), sha, note, brief.
"""

import argparse
import fcntl
import json
import os
from pathlib import Path
import subprocess
import sys
import time

DIR = ".target/lead/state"
LIST_FIELDS = ("deps", "notify")
TERMINAL = ("merged", "cancelled")
STATUSES = (
    "planned running done review queued merged failed conflict blocked waiting stalled cancelled"
).split()


def git(root, *args):
    done = subprocess.run(["git", "--no-pager", *args], cwd=root, capture_output=True, text=True)

    return done.stdout.strip() if done.returncode == 0 else ""


def default_root():
    top = subprocess.run(["git", "rev-parse", "--show-toplevel"], capture_output=True, text=True)

    return Path(top.stdout.strip() or Path(__file__).resolve().parents[2])


class Store:
    """Locked read-modify-write over the state files; use as a context manager."""

    def __init__(self, root=None, now=None):
        self.root = Path(root or default_root())
        self.dir = self.root / DIR
        self.now = now or (lambda: time.time())

    def __enter__(self):
        self.dir.mkdir(parents=True, exist_ok=True)
        self.fd = os.open(self.dir / "lock", os.O_RDWR | os.O_CREAT, 0o644)
        fcntl.flock(self.fd, fcntl.LOCK_EX)
        self.tasks = self.load("tasks.json")
        self.facts = self.load("facts.json")
        self.changes = []

        return self

    def __exit__(self, kind, *_):
        try:
            if kind is None:
                self.save("tasks.json", self.tasks)
                self.save("facts.json", self.facts)

                with open(self.dir / "events.jsonl", "a", encoding="utf-8") as f:
                    f.writelines(json.dumps(c, sort_keys=True) + "\n" for c in self.changes)
        finally:
            os.close(self.fd)

    def load(self, name):
        try:
            return json.loads((self.dir / name).read_text(encoding="utf-8"))
        except (OSError, ValueError):
            return {}

    def save(self, name, data):
        tmp = self.dir / (name + ".tmp")
        tmp.write_text(json.dumps(data, indent=1, sort_keys=True) + "\n", encoding="utf-8")
        os.replace(tmp, self.dir / name)

    def log(self, kind, key, field, old, new, by="lead"):
        stamp = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(self.now()))
        entry = {"ts": stamp, "kind": kind, "key": key, "field": field, "old": old, "new": new}
        self.changes.append({**entry, "by": by})

    def set_task(self, tid, by="lead", **fields):
        """Update task `tid` (created on first use); return the list of changed fields."""
        task = self.tasks.setdefault(tid, {"status": "planned", "deps": [], "notify": []})
        changed = []

        for field, value in fields.items():
            if field in LIST_FIELDS and isinstance(value, str):
                value = sorted(filter(None, value.split(",")))

            if field == "status" and value not in STATUSES:
                raise ValueError(f"unknown status {value!r}")

            if field == "started":
                value = int(value)

            if field == "status" and value == "running" and "started" not in task:
                task["started"] = int(self.now())

            if task.get(field) != value:
                self.log("task", tid, field, task.get(field), value, by)
                task[field] = value
                changed.append(field)

        return changed

    def set_fact(self, key, text, source=None, decision=False, by="lead"):
        old = self.facts.get(key, {})
        fact = {"text": text, "kind": "decision" if decision else "fact", "valid": True}
        fact["version"] = old.get("version", 0) + (old.get("text") != text)
        fact["ts"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(self.now()))

        if source:
            path, _, commit = source.partition("@")
            commit = git(self.root, "rev-parse", commit or "HEAD")
            blob = git(self.root, "rev-parse", f"{commit}:{path}")

            if not blob:
                raise ValueError(f"{path} not in {commit[:12] or 'HEAD'}")

            fact["source"] = {"path": path, "commit": commit, "blob": blob}

        self.log("fact", key, "text", old.get("text"), text, by)
        self.facts[key] = fact

        return fact

    def check(self, ref="HEAD"):
        """Mark facts stale whose cited blob differs at `ref`; return the newly stale keys."""
        stale = []

        for key, fact in sorted(self.facts.items()):
            source = fact.get("source")

            if not source or not fact["valid"]:
                continue

            if git(self.root, "rev-parse", f"{ref}:{source['path']}") != source["blob"]:
                fact["valid"] = False
                self.log("fact", key, "valid", True, False, "check")
                stale.append(key)

        return stale


def ready(tasks, tid):
    """A planned task whose dependencies are all merged."""
    task = tasks[tid]

    return task["status"] == "planned" and all(
        tasks.get(d, {}).get("status") == "merged" for d in task.get("deps", [])
    )


def task_line(tid, task):
    parts = [tid, task["status"], task.get("branch", "-"), (task.get("sha") or "-")[:8]]
    parts += [f"deps={','.join(task['deps'])}"] if task.get("deps") else []
    parts += [f"owner={task['owner']}"] if task.get("owner") else []
    parts += [task["note"]] if task.get("note") else []

    return "- " + " ".join(parts)


def view(tasks, facts):
    """Tier-0 index: live tasks, then decisions, stale facts and a fact count. Deterministic."""
    live = [t for t in sorted(tasks) if tasks[t]["status"] not in TERMINAL]
    done = [t for t in sorted(tasks) if tasks[t]["status"] in TERMINAL]
    lines = ["## Tasks", *(task_line(t, tasks[t]) for t in live)]
    lines += [f"- closed: {' '.join(done)}"] if done else []
    decisions = [k for k in sorted(facts) if facts[k]["kind"] == "decision" and facts[k]["valid"]]
    lines += ["", "## Decisions", *(f"- {k}: {facts[k]['text']}" for k in decisions)]
    stale = [k for k in sorted(facts) if not facts[k]["valid"]]
    lines += ["", "## Stale (cited file changed; re-verify)", *(f"- {k}" for k in stale)]
    count = sum(f["kind"] == "fact" and f["valid"] for f in facts.values())
    lines += ["", f"Facts: {count} (`scripts/dev/state get fact:KEY`, `state query`)"]

    return "\n".join(lines) + "\n"


def replace_section(text, section, body):
    """Return `text` with the body of `## section` replaced by `body` lines."""
    lines = text.rstrip("\n").split("\n")
    start = lines.index(f"## {section}") + 1
    end = next((i for i in range(start, len(lines)) if lines[i].startswith("## ")), len(lines))

    kept = [*lines[:start], *body, *([""] if end < len(lines) else []), *lines[end:]]

    return "\n".join(kept) + "\n"


def handoff_lines(tasks):
    """The handoff `## Workers` body: one line per live task (`state` holds the details)."""
    live = [t for t in sorted(tasks) if tasks[t]["status"] not in TERMINAL]

    return [task_line(t, tasks[t]) for t in live] or ["- none"]


def parse_fields(pairs):
    fields = {}

    for pair in pairs:
        key, sep, value = pair.partition("=")

        if not sep:
            sys.exit(f"expected field=value, got {pair!r}")

        fields[key] = value

    return fields


def run(args, store):
    if args.cmd == "get":
        kind, _, key = args.key.partition(":")
        table = store.tasks if kind == "task" else store.facts

        return json.dumps(table.get(key), indent=1, sort_keys=True)

    if args.cmd == "set":
        changed = store.set_task(args.id, **parse_fields(args.fields))

        return f"{args.id}: {','.join(changed) or 'unchanged'}"

    if args.cmd == "fact":
        found = store.set_fact(args.key, args.text, args.source, args.decision)

        return f"{args.key} v{found['version']}"

    if args.cmd == "query":
        rows = [
            task_line(tid, store.tasks[tid])
            for tid in sorted(store.tasks)
            if (not args.status or store.tasks[tid]["status"] == args.status)
            and (not args.ready or ready(store.tasks, tid))
        ]
        rows += [k for k in sorted(store.facts) if args.stale and not store.facts[k]["valid"]]

        return "\n".join(rows)

    if args.cmd == "check":
        return f"stale: {' '.join(store.check()) or 'none'}"

    if args.handoff:
        path = store.root / ".agents/lead-handoff.md"
        text = replace_section(
            path.read_text(encoding="utf-8"), "Workers", handoff_lines(store.tasks)
        )
        path.write_text(text, encoding="utf-8")

        return "handoff ## Workers regenerated"

    return view(store.tasks, store.facts).rstrip("\n")


def main(argv=None, root=None):
    parser = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = parser.add_subparsers(dest="cmd", required=True)
    sub.add_parser("get").add_argument("key")
    setter = sub.add_parser("set")
    setter.add_argument("id")
    setter.add_argument("fields", nargs="+")
    fact = sub.add_parser("fact")
    fact.add_argument("key")
    fact.add_argument("text")
    fact.add_argument("--source")
    fact.add_argument("--decision", action="store_true")
    query = sub.add_parser("query")
    query.add_argument("--status")
    query.add_argument("--ready", action="store_true")
    query.add_argument("--stale", action="store_true")
    sub.add_parser("check")
    sub.add_parser("view").add_argument("--handoff", action="store_true")
    args = parser.parse_args(argv)

    try:
        with Store(root) as store:
            out = run(args, store)
    except ValueError as error:
        sys.exit(str(error))

    if out:
        print(out)


if __name__ == "__main__":
    main()
