#!/usr/bin/env python3
"""Check the diagnosis layer: span source map, documented thresholds and the defect corpus.

Run `python3 scripts/profile/evaluate.py [case ...]`. Exit 1 when any check fails, so a report
change cannot silently lose a diagnosis. Part of `just check-profile-diagnosis` / lint.
"""

import re
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path[:0] = [str(ROOT / "libs/support/profile"), str(Path(__file__).parent)]

from stilra_profile import episodes, report, rule_text, spanmap, surface_report  # noqa: E402,F401
import cases  # noqa: E402

CONTRACT = ROOT / "docs/performance/trace-contract.md"
DIAGNOSIS = ROOT / "docs/performance/diagnosis.md"
MAX_REPORT_LINES = 200


def rust_sources():
    return [p for base in ("packages", "libs") for p in (ROOT / base).rglob("*.rs")]


def check_map():
    errors = []
    sources = {p: p.read_text(errors="ignore") for p in rust_sources()}
    text = CONTRACT.read_text()
    section = text.split("# Span source map", 1)[1] if "# Span source map" in text else ""
    documented = set(re.findall(r"^\| `([^`]+)` \|", section, re.MULTILINE))

    for name, (_, _, entries) in spanmap.SPANS.items():
        if not any(f'"{name}"' in body for body in sources.values()):
            errors.append(f"span map: `{name}` is not emitted by any Rust source")

        for path, function in entries:
            file = ROOT / path

            if not file.exists():
                errors.append(f"span map: `{name}` entry file {path} is missing")
            elif not re.search(rf"\bfn\s+{re.escape(function)}\b", file.read_text()):
                errors.append(f"span map: `{name}` entry {path}::{function} does not exist")

    for name in sorted(spanmap.SPANS.keys() - documented):
        errors.append(f"trace-contract.md Span source map lacks `{name}`")

    for name in sorted(documented - spanmap.SPANS.keys()):
        errors.append(f"trace-contract.md Span source map lists `{name}` missing from spanmap.py")

    errors.extend(check_tokens())

    for name in spanmap.OPTIONAL:
        if any(f'"{name}"' in body for body in sources.values()):
            print(f"note: `{name}` is now emitted; move it from OPTIONAL to SPANS and document it")

    return errors


def module_chain(file):
    """`file`, then the files of its parent modules (`dir.rs` or `dir/mod.rs`)."""
    yield file
    directory = file.parent

    while directory != ROOT and directory.name != "src":
        yield from (p for p in (directory.with_suffix(".rs"), directory / "mod.rs") if p.exists())
        directory = directory.parent


def const_value(name, file, depth=0):
    """Value of Rust `const name: u64` defined in `file` or a parent module, or None."""
    for candidate in module_chain(file):
        found = re.search(rf"\bconst\s+{name}\s*:\s*u64\s*=\s*([^;]+);", candidate.read_text())

        if found and depth < 4:
            expression = found[1].replace("u64::MAX", str((1 << 64) - 1))

            for inner in set(re.findall(r"\b(?:[a-z_]+::)*([A-Z][A-Z_0-9]+)\b", expression)):
                value = const_value(inner, candidate, depth + 1)
                expression = re.sub(rf"\b(?:[a-z_]+::)*{inner}\b", str(value), expression)

            if re.fullmatch(r"[0-9\s()+\-<]+", expression):
                return eval(expression)  # noqa: S307 - digits and operators only

            return None

    return None


def check_tokens():
    """Every mapped token names its file, and its Rust constant evaluates to the token."""
    errors = []

    for token, (_, path, constant) in spanmap.TOKENS.items():
        file = ROOT / path

        if not file.exists():
            errors.append(f"span map: token {token} file {path} is missing")
        elif constant and const_value(constant, file) != token:
            errors.append(f"span map: token {token} is not `{constant}` in {path}")

    for _, _, name, path in spanmap.FAMILIES:
        if not (ROOT / path).exists():
            errors.append(f"span map: token family {name} file {path} is missing")

    lazy = (ROOT / "packages/wm/wm/src/state/lazy.rs").read_text()
    bits = re.findall(r"pub const ([A-Z_]+): u32 = 1 << (\d+);", lazy)

    # GATE_BITS is indexed by bit; retired bits keep their name there and have no constant.
    for name, bit in bits:
        name, bit = name.lower().replace("_", "-"), int(bit)
        known = surface_report.GATE_BITS

        if bit >= len(known) or known[bit] != name:
            reported = known[bit] if bit < len(known) else "nothing"
            errors.append(f"lazy.rs gate bit {bit} is {name}, surface_report reports {reported}")

    return errors


def check_thresholds():
    doc = DIAGNOSIS.read_text() if DIAGNOSIS.exists() else ""
    errors = []

    for table in (rule_text.THRESHOLDS, episodes.THRESHOLDS):
        for key, value in table.items():
            if not re.search(rf"`{key}`[^\n]*\b{re.escape(str(value))}\b", doc):
                errors.append(f"diagnosis.md does not document `{key}` = {value}")

    for rule in rule_text.CLASSES:
        if f"`{rule}`" not in doc:
            errors.append(f"diagnosis.md does not describe rule `{rule}`")

    return errors


def run_case(name, builder, rule, entry, surface, extra=None):
    extra = extra or {}

    with tempfile.TemporaryDirectory() as directory:
        builder().write(directory)
        data = report.report(Path(directory))
        lines = (Path(directory) / "report.md").read_text().count("\n")

    diagnosis = data["diagnosis"]
    found = [f for f in diagnosis["findings"] if f["tier"] >= 1]
    errors = []

    if rule is None:
        if found:
            errors.append(f"{name}: expected no findings, got {[f['rule'] for f in found]}")

        if name == "fence-wait" and not any(e["wait_ms"] >= 1000 for e in diagnosis["episodes"]):
            errors.append(f"{name}: fence wait was not reported as wait time")
    else:
        top = diagnosis["findings"][0] if diagnosis["findings"] else None

        if top is None or top["rule"] != rule:
            ranked = [f["rule"] for f in diagnosis["findings"]]
            errors.append(
                f"{name}: top finding {top and top['rule']}, expected {rule} (ranked {ranked})"
            )
        else:
            if entry and not any(entry in e for e in top["entries"]):
                errors.append(f"{name}: entries {top['entries']} lack {entry}")

            if surface is not None and top["culprit"].get("surface") != surface:
                errors.append(f"{name}: culprit {top['culprit']} is not surface {surface}")

    labels = [e["label"] for e in diagnosis["episodes"]]

    if extra.get("episode") and extra["episode"] not in labels:
        errors.append(f"{name}: episodes {labels} lack {extra['episode']}")

    top = diagnosis["findings"][0] if diagnosis["findings"] else None

    for key in ("app_id", "pid"):
        if key in extra and (top is None or top["culprit"].get(key) != extra[key]):
            errors.append(f"{name}: culprit {top and top['culprit']} lacks {key} {extra[key]}")

    if lines > MAX_REPORT_LINES:
        errors.append(f"{name}: report.md has {lines} lines (> {MAX_REPORT_LINES})")

    return errors


def check_commit_report():
    """A desync dmabuf client committing every 3 ms: 1 commit per wake, 2/3 of wakes commit-free."""
    from stilra_profile import commit_report

    wakes = [
        {"ts": i * 1000.0, "dur": 300.0, "args": {"arg0": 2 if i % 3 == 0 else 7}}
        for i in range(300)
    ]
    commits = [
        {"ts": i * 3000.0 + 10, "args": {"arg0": 7, "arg1": 42, "arg2": 2 | 4 | 8, "arg3": i}}
        for i in range(100)
    ]
    summary = commit_report.summarize(
        {"event-handler": wakes, "surface-commit": commits},
        {7: "firefox"},
        0.3,
        {7: set(range(40))},
    )
    row = summary and summary["surfaces"][0]
    expected = (
        summary
        and round(summary["commits_per_s"]) == 333
        and round(summary["wakes_per_s"]) == 1000
        and summary["wakes_without_commit"] == 200
        and row["commits_per_wake"] == 1.0
        and row["coalesced"] == 60
        and row["kinds"] == {"dmabuf": 100}
        and row["flags"]["fenced"] == 100
        and row["flags"]["subsurface"] == 100
        and row["flags"]["sync"] == 0
    )

    errors = [] if expected else [f"commit report: unexpected summary {summary}"]

    from stilra_profile import flows

    def event(name, ns, a0=0, a2=0):
        return {
            "name": name,
            "ts": ns / 1000,
            "pid": 1,
            "tid": 2,
            "args": {"arg0": a0, "arg1": 0, "arg2": a2},
        }

    attribution = {
        "client-commit": [event("client-commit", 1000, 7), event("client-commit", 2000, 7)],
        "flow": [
            event("surface-applied", 1500, 7, 1000),
            event("surface-superseded", 2100, 7, 1000),
            event("output-frame", 1600),
        ],
    }
    attribution["flow"][1]["args"].update(arg1=1000, arg2=2000)
    phases = [(e["name"], e["ph"]) for e in flows.commit_flows(attribution)]
    expected = [("superseded", "s"), ("superseded", "f")] + [("commit", ph) for ph in "stf"]

    if phases != expected:
        errors.append(f"commit flows: unexpected phases {phases}")

    return errors


def check_ab():
    """Noise inside a side is not a regression; a shift beyond it is; one run is unknown."""
    from stilra_profile import ab

    def runs(p99s, wakes):
        return [{"frame_p99_ns:HDMI": p99, "wakes_per_s": wake} for p99, wake in zip(p99s, wakes)]

    base = runs([8.0e6, 8.2e6, 7.9e6, 8.1e6, 8.0e6], [2400, 2450, 2380, 2420, 2410])
    noisy = runs([8.1e6, 7.9e6, 8.2e6, 8.0e6, 8.1e6], [2410, 2440, 2390, 2400, 2430])
    slower = runs([9.0e6, 9.2e6, 8.9e6, 9.1e6, 9.0e6], [1200, 1250, 1180, 1220, 1210])
    errors = []
    same = ab.compare_runs(base, noisy)
    shift = ab.compare_runs(base, slower)
    verdicts = {r["metric"]: r["verdict"] for r in shift["rows"]}
    single = ab.compare_runs(base[:1], slower[:1])

    if same["status"] != "pass" or {r["verdict"] for r in same["rows"]} != {"within noise"}:
        errors.append(f"ab: noise flagged {same['rows']}")

    if shift["status"] != "regression" or verdicts != {
        "frame_p99_ns:HDMI": "regression",
        "wakes_per_s": "improvement",
    }:
        errors.append(f"ab: shift verdicts {verdicts} status {shift['status']}")

    if any(r["significant"] is not None for r in single["rows"]):
        errors.append("ab: a single run per side must report noise unknown")

    return errors


def main(names):
    errors = check_map() + check_thresholds() + check_commit_report() + check_ab()

    for name, spec in cases.CASES.items():
        if not names or name in names:
            try:
                errors += run_case(name, *spec)
            except Exception as error:
                errors.append(f"{name}: report failed: {error!r}")

    for error in errors:
        print(f"FAIL {error}")

    print(f"profile diagnosis: {len(errors)} failure(s), {len(cases.CASES)} corpus cases")

    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
