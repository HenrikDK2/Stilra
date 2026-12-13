"""Replay the lead's append-only journal. Run without arguments to resume."""

import fcntl
import json
import sys
import time
from pathlib import Path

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
    if action == "start":
        key = [event["area"].strip().casefold(), event["technique"].strip().casefold()]
        require(all(key) and key not in s["attempted"], "empty or duplicate experiment")
        require(
            role not in active and all(x["key"][0] != key[0] for x in active.values()),
            "agent or area busy",
        )
        require(s["baseline"] and event["base"] == s["baseline"], "refresh baseline")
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


def main():
    with (ROOT / "events.jsonl").open("a+") as journal:
        fcntl.flock(journal, fcntl.LOCK_EX)
        journal.seek(0)
        state = fresh(1, None)
        for line in journal:
            state = apply(state, json.loads(line))
        if len(sys.argv) > 1:
            event = json.loads(sys.argv[1])
            event["time"] = int(time.time())
            state = apply(state, event)
            journal.write(json.dumps(event, sort_keys=True) + "\n")
        for run in state["active"].values():
            run["remaining_seconds"] = max(0, run["deadline"] - int(time.time()))
        print(json.dumps(state, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
