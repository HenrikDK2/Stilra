"""Replay the lead's append-only journal. Run without arguments to resume."""

import fcntl
import hashlib
import json
import sys
import time
from pathlib import Path

from stress_coverage import check_coverage

ROOT = Path(__file__).resolve().parent
ROLES = ("cpu", "gpu", "latency")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def fresh(cycle, baseline):
    return {
        "cycle": cycle,
        "baseline": baseline,
        "failures": dict.fromkeys(ROLES, 0),
        "active": {},
        "stress": {},
        "attempted": [],
        "notes": {},
        "supervisor": False,
    }


def apply(s, event):
    action = event["action"]
    role = event["role"]
    require(event["cycle"] == s["cycle"], "stale cycle")
    require(event["note"].strip(), "evidence or next step required")
    if action == "restart":
        require(role == "supervisor" and s["supervisor"], "review after all removals")
        require(event["archive"] and event["strategy"], "archive and strategy required")
        return fresh(s["cycle"] + 1, s["baseline"])
    require(role in ROLES and s["failures"][role] < 3, "unknown or removed agent")
    active = s["active"]
    if action == "stress":
        require(
            event["command"] == "just bench-stress"
            and event["profile"] == "release"
            and event["status"] == 0
            and event["sha"]
            and event["reports"],
            "full release stress test required",
        )
        require(event["run"] not in s["stress"], "duplicate stress run")
        s["stress"][event["run"]] = [role, event["sha"]]
    elif action == "start":
        key = [event["area"].strip().casefold(), event["technique"].strip().casefold()]
        require(all(key) and key not in s["attempted"], "empty or duplicate experiment")
        require(
            role not in active and all(x["key"][0] != key[0] for x in active.values()),
            "agent or area busy",
        )
        require(s["baseline"] and event["base"] == s["baseline"], "refresh baseline")
        require(
            [role, event["base"]] in s["stress"].values(),
            "agent needs stress evidence on this base",
        )
        s["attempted"].append(key)
        active[role] = {
            "key": key,
            "base": event["base"],
            "deadline": event["time"] + 1200,
        }
    elif action == "baseline":
        require(
            not s["baseline"] and event["sha"] and event["metrics"],
            "initial baseline only",
        )
        require(
            all([r, event["sha"]] in s["stress"].values() for r in ROLES),
            "all three agents must stress-test the initial base",
        )
        s["baseline"] = event["sha"]
    elif action in ("accept", "reject", "interrupt"):
        require(role in active, "no active round")
        run = active[role]
        if action == "accept":
            require(event["time"] <= run["deadline"], "area expired")
            require(
                event["reviewer"] in ROLES and event["reviewer"] != role,
                "independent reproduction required",
            )
            require(
                event["base"] == s["baseline"]
                and event["sha"] != event["base"]
                and event["sha"]
                and event["metrics"]
                and event["gates"],
                "missing validation",
            )
            for participant in (role, event["reviewer"]):
                for revision in (event["base"], event["sha"]):
                    require(
                        [participant, revision] in s["stress"].values(),
                        "author and reviewer need base and candidate stress evidence",
                    )
            s["baseline"] = event["sha"]
            s["failures"][role] = 0
        elif action == "reject":
            s["failures"][role] += 1
        del active[role]
    else:
        require(action == "checkpoint", "unknown action")
    s["notes"][role] = event["note"]
    s["supervisor"] = min(s["failures"].values()) >= 3
    return s


def verify_reports(event):
    if event["action"] != "stress":
        return
    folder = (ROOT / event["run"]).resolve()
    require(folder.is_relative_to(ROOT) and folder != ROOT, "invalid evidence folder")
    require(
        folder.parent == ROOT / f"cycle-{event['cycle']}"
        and folder.name.startswith(f"{event['role']}-{event['sha'][:12]}-"),
        "wrong cycle, role or revision",
    )
    reports = event["reports"]
    require(
        set(reports)
        == {"stress.md", "report.md", "desktop.md", "firefox-focus.md", "run.log"},
        "incomplete stress evidence",
    )
    for name, digest in reports.items():
        path = folder / name
        require(path.resolve().parent == folder and path.is_file(), "missing evidence")
        data = path.read_bytes()
        require(
            data.strip() and hashlib.sha256(data).hexdigest() == digest,
            "changed stress evidence",
        )
    log = (folder / "run.log").read_text()
    require(
        log.startswith(f"{event['role']} {event['sha']} just bench-stress release\n"),
        "wrong stress run identity",
    )
    require(
        "bench-stress workload " in log,
        "unfinished stress test",
    )
    check_coverage(folder)
    text = (folder / "stress.md").read_text()
    require(
        "planned windows unconfirmed" not in text
        and "WM trace unavailable" not in text,
        "incomplete workload or trace",
    )
    require(
        "Fixture devices and private D-Bus only" in (folder / "desktop.md").read_text(),
        "incomplete desktop coverage",
    )


def main():
    with (ROOT / "events.jsonl").open("a+") as journal:
        fcntl.flock(journal, fcntl.LOCK_EX)
        journal.seek(0)
        state = fresh(1, None)
        for line in journal:
            event = json.loads(line)
            verify_reports(event)
            state = apply(state, event)
        if len(sys.argv) > 1:
            event = json.loads(sys.argv[1])
            event["time"] = int(time.time())
            verify_reports(event)
            state = apply(state, event)
            journal.write(json.dumps(event, sort_keys=True) + "\n")
        for run in state["active"].values():
            run["remaining_seconds"] = max(0, run["deadline"] - int(time.time()))
        print(json.dumps(state, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
