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

from stilra_profile import episodes, report, rule_text, spanmap  # noqa: E402,F401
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

    for token, (_, path) in spanmap.TOKENS.items():
        if not (ROOT / path).exists():
            errors.append(f"span map: token {token} file {path} is missing")

    for name in spanmap.OPTIONAL:
        if any(f'"{name}"' in body for body in sources.values()):
            print(f"note: `{name}` is now emitted; move it from OPTIONAL to SPANS and document it")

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


def main(names):
    errors = check_map() + check_thresholds()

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
