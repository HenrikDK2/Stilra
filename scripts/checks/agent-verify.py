#!/usr/bin/env python3
"""Trusted, noninteractive plan/acceptance gate. Run outside implementer control."""

import argparse
import hashlib
import json
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys


class Reject(ValueError):
    pass


def need(ok, message):
    if not ok:
        raise Reject(message)


def load(path):
    def unique(pairs):
        out = {}

        for k, v in pairs:
            need(k not in out, f"duplicate key: {k}")
            out[k] = v

        return out

    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique)


def text(value):
    return isinstance(value, str) and bool(value.strip())


def texts(value, nonempty=True):
    return isinstance(value, list) and (bool(value) or not nonempty) and all(text(v) for v in value)


def sha(value):
    return isinstance(value, str) and re.fullmatch(r"(?:[a-f0-9]{40}|[a-f0-9]{64})", value)


def paths(value):
    need(texts(value), "path list must be nonempty")

    for p in value:
        clean = p.rstrip("/")
        need(
            clean
            and PurePosixPath(clean).as_posix() == clean
            and not p.startswith("/")
            and all(x not in ("..", ".", ".git") for x in clean.split("/"))
            and "\\" not in p
            and not any(ord(c) < 32 for c in p),
            f"unsafe path: {p!r}",
        )

    need(len(set(value)) == len(value), "duplicate paths")


def covered(path, patterns):
    return any(path.startswith(p) if p.endswith("/") else path == p for p in patterns)


def command(row):
    need(isinstance(row, dict) and texts(row.get("argv")), "argv required; no shell strings")
    need(all("\0" not in v for v in row["argv"]), "invalid argv")
    t = row.get("timeout_s")
    need(type(t) is int and 1 <= t <= 86400, "timeout_s must be 1..86400")


def plan(p):
    need(isinstance(p, dict) and p.get("version") == 1, "unsupported plan version")

    for k in ("task", "goal", "implementer", "reuse"):
        need(text(p.get(k)), f"{k} required")

    need(sha(p.get("base")), "full base SHA required")

    for k in ("contracts", "acceptance", "plan"):
        need(texts(p.get(k)), f"{k} required")

    need(p.get("open_risks") == [], "resolve or escalate open risks before approval")
    need(texts(p.get("risk_evidence"), False), "risk_evidence list required")
    paths(p.get("owned"))
    paths(p.get("freeze"))
    gates = p.get("gates")
    need(isinstance(gates, list) and bool(gates), "at least one acceptance gate required")
    names = set()

    for g in gates:
        command(g)
        n = g.get("name")
        need(
            isinstance(n, str)
            and re.fullmatch(r"[A-Za-z0-9_-]+", n)
            and n not in names
            and n not in ("red", "green"),
            "invalid/duplicate gate name",
        )
        names.add(n)

    need(p.get("kind") in ("behavior", "maintenance", "docs"), "explicit task kind required")
    reg = p.get("regression")

    if p["kind"] == "behavior":
        command(reg)
        paths(reg.get("test_paths"))
        need(
            type(reg.get("red_exit")) is int and 1 <= reg["red_exit"] <= 125,
            "expected red exit required",
        )
        need(
            text(reg.get("assertion"))
            and "\n" not in reg["assertion"]
            and "\r" not in reg["assertion"],
            "exact failing assertion output line required",
        )
    else:
        need(
            reg is None and text(p.get("no_regression_reason")),
            "protected non-behavior justification required",
        )

    return p


def git(root, *args):
    r = subprocess.run(
        ["git", "--no-optional-locks", "-C", str(root), *args],
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=False,
    )
    need(r.returncode == 0, f"git {args[0]} failed: {r.stderr.decode(errors='replace').strip()}")

    return r.stdout


def clean(root, revision):
    need(
        Path(git(root, "rev-parse", "--show-toplevel").decode().strip()).resolve() == root,
        "checkout must be repository root",
    )
    need(git(root, "rev-parse", "HEAD").decode().strip() == revision, "checkout revision mismatch")
    need(
        not git(root, "status", "--porcelain=v1", "-z", "--untracked-files=all"),
        "checkout not clean",
    )


def changed(root, a, b):
    return [
        v.decode("utf-8", errors="surrogateescape")
        for v in git(root, "diff", "--name-only", "--no-renames", "-z", a, b, "--").split(b"\0")
        if v
    ]


def ancestry(root, a, b):
    git(root, "merge-base", "--is-ancestor", a, b)


def review(p, r, revision, policy_digest):
    need(
        isinstance(r, dict) and r.get("task") == p["task"] and r.get("revision") == revision,
        "review does not match task/revision",
    )
    need(r.get("policy_sha256") == policy_digest, "review is not pinned to this policy")
    need(
        text(r.get("session")) and r["session"] != p["implementer"],
        "fresh independent reviewer required",
    )
    need(r.get("result") == "pass" and r.get("findings") == [], "review has unresolved findings")
    need(
        r.get("acceptance") == p["acceptance"] and texts(r.get("evidence")),
        "review coverage/evidence missing",
    )


def outside(path, roots):
    need(
        not any(path.is_relative_to(r) for r in roots),
        "policy/review/evidence must be outside checkouts",
    )


def file_digest(path):
    h = hashlib.sha256()

    with path.open("rb") as f:
        for block in iter(lambda: f.read(65536), b""):
            h.update(block)

    return h.hexdigest()


def run(root, revision, row, name, output, report, expected=0, assertion=None, forbidden=None):
    clean(root, revision)
    log = output / (name + ".log")
    item = {
        "name": name,
        "revision": revision,
        "argv": row["argv"],
        "expected_exit": expected,
        "log": log.name,
    }
    report["gates"].append(item)

    with log.open("xb") as f:
        try:
            result = subprocess.run(
                row["argv"],
                cwd=root,
                stdin=subprocess.DEVNULL,
                stdout=f,
                stderr=subprocess.STDOUT,
                timeout=row["timeout_s"],
                check=False,
            )
            item["exit"] = result.returncode
        except subprocess.TimeoutExpired:
            item["exit"] = "timeout"
        except OSError as exc:
            item["exit"] = "launch_error"
            item["error"] = str(exc)

    item["log_sha256"] = file_digest(log)
    need(item["exit"] == expected, f"{name}: unexpected exit {item['exit']}; see {log}")

    if assertion is not None:
        with log.open("rb") as f:
            item["assertion_found"] = any(line.rstrip(b"\r\n") == assertion.encode() for line in f)

        need(item["assertion_found"], "red did not demonstrate the approved assertion")

    if forbidden is not None:
        with log.open("rb") as f:
            need(
                not any(line.rstrip(b"\r\n") == forbidden.encode() for line in f),
                "green still reports the approved failing assertion",
            )

    clean(root, revision)
    item["passed"] = True


def verify(args, p):
    green, red = args.green.resolve(), args.red.resolve() if args.red else None
    roots = [green] + ([red] if red else [])
    need(
        not red or (not green.is_relative_to(red) and not red.is_relative_to(green)),
        "separate checkouts required",
    )

    for path in (args.policy, args.review, args.output, Path(__file__)):
        outside(path.resolve(), roots)

    need(sha(args.candidate), "full candidate SHA required")
    clean(green, args.candidate)
    ancestry(green, p["base"], args.candidate)
    delta = changed(green, p["base"], args.candidate)
    need(delta and all(covered(x, p["owned"]) for x in delta), "empty or out-of-scope change")
    policy_digest = file_digest(args.policy)
    review(p, load(args.review), args.candidate, policy_digest)
    reg = p.get("regression")

    if reg:
        need(red and sha(args.red_sha), "red checkout and full red SHA required")
        clean(red, args.red_sha)
        need(
            git(red, "rev-list", "--parents", "-n", "1", args.red_sha).decode().split()
            == [args.red_sha, p["base"]],
            "red must be one test-only commit directly on base",
        )
        ancestry(green, args.red_sha, args.candidate)
        red_delta = changed(red, p["base"], args.red_sha)
        need(
            red_delta
            and all(covered(x, reg["test_paths"]) and covered(x, p["owned"]) for x in red_delta),
            "red commit changes unapproved non-test paths",
        )
        need(
            not any(
                covered(x, p["freeze"]) and not covered(x, reg["test_paths"]) for x in red_delta
            ),
            "red modifies protected harness outside approved tests",
        )
        after_red = changed(green, args.red_sha, args.candidate)
        need(
            after_red and not any(covered(x, reg["test_paths"] + p["freeze"]) for x in after_red),
            "approved tests/harness changed after red (or no product change)",
        )
    else:
        need(not red and not args.red_sha, "unexpected regression checkpoint")
        need(
            not any(covered(x, p["freeze"]) for x in delta),
            "protected tests/harness changed without approval",
        )

    output = args.output.resolve()
    output.mkdir(parents=False, exist_ok=False)
    report = {
        "task": p["task"],
        "base": p["base"],
        "candidate": args.candidate,
        "red": args.red_sha,
        "policy_sha256": policy_digest,
        "review_sha256": file_digest(args.review),
        "gates": [],
        "result": "fail",
    }

    try:
        if reg:
            run(red, args.red_sha, reg, "red", output, report, reg["red_exit"], reg["assertion"])
            run(green, args.candidate, reg, "green", output, report, forbidden=reg["assertion"])

        for gate in p["gates"]:
            run(green, args.candidate, gate, gate["name"], output, report)

        report["result"] = "pass"
    except (Reject, OSError) as exc:
        report["error"] = str(exc)
        raise
    finally:
        (output / "result.json").write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8")

    print(f"PASS {p['task']} {args.candidate}: {output / 'result.json'}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="mode", required=True)
    sub.add_parser("plan").add_argument("policy", type=Path)
    v = sub.add_parser("verify")
    v.add_argument("policy", type=Path)
    v.add_argument("--review", type=Path, required=True)
    v.add_argument("--green", type=Path, required=True)
    v.add_argument("--candidate", required=True)
    v.add_argument("--red", type=Path)
    v.add_argument("--red-sha")
    v.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()

    try:
        p = plan(load(args.policy))

        if args.mode == "plan":
            print("PLAN VALID (structure only; trusted lead approves and protects the contents)")
        else:
            verify(args, p)
    except (OSError, ValueError, TypeError, KeyError) as exc:
        parser.exit(2, f"REJECT: {exc}\n")


if __name__ == "__main__":
    main()
