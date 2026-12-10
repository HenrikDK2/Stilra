"""Deterministic lead state machine: observations in, task updates + digest items + actions out.

`step` is pure (no git, no clock, no files) so fault histories replay in tests. Items are the only
things that need the lead model: each carries a dedupe key (task, condition, sha) so one fact is
reported once, and `wake` (False: deferred until a waking item or DEFER_MAX). Script actions
(`enqueue`) run without inference, only for tasks the lead marked `merge=auto`.
"""

from orch_state import TERMINAL

STALL = 60 * 60  # tip age without a terminal status
NO_BRANCH = 30 * 60  # dispatched, no branch pushed yet
DEFER_MAX = 2 * 3600
DIGEST_BYTES = 1000


def item(key, tid, text, wake=True):
    return {"key": key, "task": tid, "text": text, "wake": wake}


def short(sha):
    return (sha or "-")[:8]


def ago(seconds):
    return (
        f"{seconds // 60}m" if seconds < 3600 else f"{seconds // 3600}h{seconds % 3600 // 60:02d}m"
    )


def tell(tasks, tid, text):
    """A ready-to-send relay line for task `tid`'s session."""
    owner = tasks.get(tid, {}).get("owner", f"<{tid} session>")

    return f'send_message {owner} "{text}"'


def from_queue(tid, task, entry):
    """(fields, items) from the merge queue entry of the task's branch, or None."""
    state, status = entry["state"], task["status"]

    if state == "merged" and status != "merged":
        archive = item(f"{tid}:archive", tid, f"archive_session {task.get('owner', '-')}", False)

        return {"status": "merged"}, [archive] if task.get("owner") else []

    if state == "failed" and status in ("queued", "review", "done"):
        text = f"{tid} merge failed: {entry.get('detail', '')[:120]}"

        return {"status": "failed"}, [item(f"{tid}:mergefail:{short(task.get('sha'))}", tid, text)]

    if state in ("pending", "running") and status != "queued":
        return {"status": "queued"}, []

    return None


def done_branch(tasks, tid, task, seen, actions):
    """Fields and items for a branch whose tip declares done."""
    sha = short(seen["sha"])

    if seen["failed"]:
        gates = " ".join(f"{g}={seen['gates'][g]}" for g in seen["failed"])
        text = tell(tasks, tid, f"{tid}: gate {gates} failed at {sha}; fix, push, mark done again")

        return {"status": "failed"}, [item(f"{tid}:gate:{sha}", tid, text)]

    if seen["conflict"]:
        text = tell(
            tasks, tid, f"{tid}: {sha} conflicts with main; merge origin/main, resolve, push"
        )

        return {"status": "conflict"}, [item(f"{tid}:conflict:{sha}", tid, text)]

    items = []

    for target in task.get("notify", []):
        if tasks.get(target, {}).get("listen") != "wait":
            text = tell(tasks, target, f"{tid} done {sha} ({task.get('branch')})")
            items.append(item(f"{tid}:relay:{target}:{sha}", tid, text))

    if task.get("merge") == "auto" and seen["ahead"]:
        if task["status"] != "queued":
            actions.append(("enqueue", task["branch"], tid))

        return {"status": "queued"}, items

    branch = task.get("branch")
    text = f"review {tid} {sha} (+{seen['ahead']}): scripts/dev/merge --queue {branch} --tag {tid}"

    return {"status": "review"}, [*items, item(f"{tid}:review:{sha}", tid, text)]


def from_branch(tasks, tid, task, seen, now, actions):
    status, sha = seen["status"], short(seen["sha"])
    fields = {"sha": seen["sha"]}

    if status in ("blocked", "waiting"):
        text = f"{tid} {status}: {seen['ask'][:200] or '(no Worker-Ask)'} -> reply " + tell(
            tasks, tid, "<answer>"
        )

        return {**fields, "status": status}, [item(f"{tid}:ask:{sha}", tid, text)]

    if status == "done":
        more, items = done_branch(tasks, tid, task, seen, actions)

        return {**fields, **more}, items

    if now - seen["time"] > STALL:
        owner = task.get("owner", "-")
        age = ago(now - seen["time"])
        text = f"{tid} stalled: tip {sha} {age} old, no status; get_session {owner}"

        return {**fields, "status": "stalled"}, [item(f"{tid}:stall:{sha}", tid, text)]

    return {**fields, "status": "running"}, []


def step(tasks, observed, queue, now):
    """Return (updates {tid: fields}, items, actions) for one pass. Never mutates the inputs."""
    updates, items, actions = {}, [], []
    after = {tid: dict(task) for tid, task in tasks.items()}

    for tid in sorted(tasks):
        task = tasks[tid]

        if task["status"] == "merged" and task.get("owner"):
            # Merged by `merge` directly (journal + state): archive once, deferred.
            text = f"archive_session {task['owner']}"
            items.append(item(f"{tid}:archive", tid, text, False))

        if task["status"] in TERMINAL or task["status"] == "planned":
            continue

        entry = queue.get(task.get("branch"))
        result = from_queue(tid, task, entry) if entry else None
        seen = observed.get(tid)

        if result is None and entry and task["status"] in ("queued", "failed"):
            # Queued: the runner owns it. Failed: stays failed until the worker pushes again.
            if task["status"] == "queued" or not seen or seen["sha"] == task.get("sha"):
                continue

        if result is None:
            if seen is None:
                started = task.get("started", now)

                if task["status"] == "running" and now - started > NO_BRANCH:
                    text = f"{tid}: no branch {ago(now - started)} after dispatch; get_session"
                    items.append(item(f"{tid}:nobranch", tid, f"{text} {task.get('owner', '-')}"))

                continue

            result = from_branch(tasks, tid, task, seen, now, actions)

        fields, found = result
        fields = {k: v for k, v in fields.items() if task.get(k) != v}

        if fields:
            updates[tid] = fields
            after[tid].update(fields)

        items += found

    for tid in sorted(after):
        task = after[tid]
        deps = task.get("deps", [])

        if task["status"] == "planned" and all(
            after.get(d, {}).get("status") == "merged" for d in deps
        ):
            brief = task.get("brief", "write the brief")
            items.append(item(f"{tid}:dispatch", tid, f"dispatch {tid}: create_session ({brief})"))

    return updates, items, actions


def select(items, memory, now):
    """Filter already-reported items; return (digest items or [], memory). Pure."""
    emitted = dict(memory.get("emitted", {}))
    deferred = [d for d in memory.get("deferred", []) if d["key"] not in emitted]
    fresh = [
        i for i in items if i["key"] not in emitted and i["key"] not in {d["key"] for d in deferred}
    ]
    deferred += [{**i, "since": now} for i in fresh if not i["wake"]]
    wake = [i for i in fresh if i["wake"]]
    overdue = any(now - d["since"] > DEFER_MAX for d in deferred)

    if not wake and not overdue:
        return [], {"emitted": emitted, "deferred": deferred}

    out = wake + [{k: v for k, v in d.items() if k != "since"} for d in deferred]
    emitted.update({i["key"]: now for i in out})

    return out, {"emitted": emitted, "deferred": []}


def digest(items, stamp, limit=DIGEST_BYTES):
    """(text <= limit bytes, overflow lines) for the lead; overflow goes to a file."""
    head = f"orchestrate {stamp}: {len(items)} item(s); `scripts/dev/state view` for state"
    lines, rest = [head], []

    for found in items:
        line = "- " + found["text"]
        size = sum(len(x.encode()) + 1 for x in lines) + len(line.encode()) + 60

        (lines if size <= limit and not rest else rest).append(line)

    if rest:
        lines.append(f"+{len(rest)} more: .target/lead/state/digest-full.txt")

    return "\n".join(lines), rest
