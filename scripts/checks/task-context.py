#!/usr/bin/env python3
"""Read-only, deterministic context lookup over Stilra's canonical Markdown."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[2]
KINDS = ("spec", "policy", "layout", "journey", "trace", "reference")
HEADING = re.compile(r"^ {0,3}#{1,6}\s+(.+?)\s*#*\s*$")
FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})")
GATES = {
    "defect": ["coding.issue-review", "verification.regressions"],
    "security": ["coding.issue-review", "verification.regressions"],
    "rendering": ["verification.regressions"],
    "input": ["verification.regressions"],
    "visual": ["verification.regressions", "design.evidence", "lead.review"],
    "preferences": ["coding.preferences", "verification.regressions"],
    "performance": ["performance.measurement", "profiling.commands"],
    "guest": ["verification.regressions", "journey.guest"],
    "session": ["verification.regressions", "journey.guest"],
    "docs": ["docs.verification"],
}


def headings(lines):
    fence = None

    for i, line in enumerate(lines):
        marker = FENCE.match(line)

        if marker:
            token = marker[1]

            if fence is None:
                fence = token
            elif token[0] == fence[0] and len(token) >= len(fence) and line.strip() == token:
                fence = None

            continue

        if fence is None and (match := HEADING.match(line)):
            yield i, match[1]

    if fence:
        raise ValueError("unclosed Markdown fence")


def read_index(root):
    raw = json.loads(
        (root / "docs/context-index.json").read_text(encoding="utf-8"),
        object_pairs_hook=unique_keys,
    )

    if raw.get("version") != 1 or not isinstance(raw.get("contracts"), dict):
        raise ValueError("unsupported context index")

    entries, cache = {}, {}

    for id_, row in raw["contracts"].items():
        if not re.fullmatch(r"[a-z][a-z0-9.-]*", id_) or not isinstance(row, dict):
            raise ValueError(f"invalid contract: {id_}")

        if set(row) - {"kind", "file", "heading", "requires", "related", "aliases"}:
            raise ValueError(f"unknown metadata: {id_}")

        file = row["file"]
        path = (root / file).resolve()

        if not path.is_relative_to((root / "docs").resolve()) or path.suffix != ".md":
            raise ValueError(f"unsafe source: {file}")

        if row["kind"] not in KINDS or row["kind"] in ("layout", "journey"):
            raise ValueError(f"invalid contract kind: {id_}")

        for field in ("requires", "related", "aliases"):
            vals = row.get(field, [])

            if (
                not isinstance(vals, list)
                or not all(isinstance(v, str) for v in vals)
                or len(set(vals)) != len(vals)
            ):
                raise ValueError(f"invalid {field}: {id_}")

        if path not in cache:
            lines = path.read_text(encoding="utf-8").splitlines()
            cache[path] = lines, list(headings(lines))

        lines, hs = cache[path]

        if "heading" in row:
            matches = [i for i, (_, name) in enumerate(hs) if name == row["heading"]]

            if len(matches) != 1:
                raise ValueError(f"{id_}: heading missing or ambiguous: {row['heading']}")

            n = matches[0]
            start = hs[n][0]
            end = hs[n + 1][0] if n + 1 < len(hs) else len(lines)
        else:
            start, end = 0, len(lines)

        body = "\n".join(lines[start:end]).rstrip() + "\n"
        entries[id_] = dict(row, start=start + 1, end=end, body=body)

    derive_entries(root, entries)

    for id_, row in entries.items():
        for dep in row.get("requires", []) + row.get("related", []):
            if dep not in entries or dep == id_:
                raise ValueError(f"{id_}: invalid dependency {dep}")

    closure(entries, entries)

    return entries


def unique_keys(pairs):
    result = {}

    for k, v in pairs:
        if k in result:
            raise ValueError(f"duplicate JSON key: {k}")

        result[k] = v

    return result


def closure(entries, ids):
    ordered, active, done = [], set(), set()

    def visit(id_):
        if id_ not in entries:
            raise ValueError(f"unknown contract: {id_}; use list/search")

        if id_ in active:
            raise ValueError(f"required dependency cycle at {id_}")

        if id_ in done:
            return

        active.add(id_)

        for dep in entries[id_].get("requires", []):
            visit(dep)

        active.remove(id_)
        done.add(id_)
        ordered.append(id_)

    for id_ in ids:
        visit(id_)

    return ordered


def digest(row):
    # Include metadata so changed dependency/related rules invalidate reuse.
    data = {k: v for k, v in row.items() if k not in ("start", "end")}
    return hashlib.sha256(json.dumps(data, sort_keys=True, ensure_ascii=False).encode()).hexdigest()


def location(row):
    return f"{row['file']}:{row['start']}-{row['end']}"


def show(entries, ids, known=None):
    order = closure(entries, ids)
    known = known or {}
    manifest = {id_: digest(entries[id_]) for id_ in order}
    print("Requested:", ", ".join(ids))
    seen = set()
    related = set()

    for id_ in order:
        row = entries[id_]
        print(f"\n--- {id_} | {location(row)} ---")

        if known.get(id_) == manifest[id_]:
            print("Unchanged; text omitted ONLY because caller asserted retained context.")
        else:
            key = row["file"], row["start"], row["end"]

            if key not in seen:
                print(row["body"], end="")
                seen.add(key)
            else:
                print("Same source section already emitted.")

        related.update(dep for dep in row.get("related", []) if dep not in manifest)

    if related:
        print("\nRelated (lookup if affected):", ", ".join(sorted(related)))

    return {"version": 1, "contracts": manifest}


def terms(text):
    return re.findall(r"[\w.-]+", text.casefold())


def matches(query, text):
    return all(word in text.casefold() for word in query)


def layout_rows(root):
    # The numbered layout files are consecutive fragments of one tree.
    # Return original lines with ancestor context; do not infer valid source paths.
    stack = []

    for path in sorted(
        (root / "docs/architecture").glob("architecture-layout-*.md"),
        key=lambda p: int(p.stem.rsplit("-", 1)[1]),
    ):
        for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if not line.strip() or line.startswith(("#", "```")):
                continue

            indent = len(line) - len(line.lstrip())

            while stack and stack[-1][0] >= indent:
                stack.pop()

            context = " > ".join(x[1] for x in stack)
            yield f"{path.relative_to(root).as_posix()}:{n}", line.strip(), context
            stack.append((indent, line.strip().split("  ", 1)[0].strip()))


def journey_rows(root):
    for path in sorted((root / "docs/testing").glob("journey-*.md")):
        if not path.name.startswith(("journey-case-notes-", "journey-nixos-vm")):
            continue

        for n, line in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
            if (
                line.startswith(("|", "- "))
                and not re.fullmatch(r"\|[ |:-]+\|", line)
                and not re.match(r"^\| (Surface|Guest coverage) \|", line)
            ):
                yield f"{path.relative_to(root).as_posix()}:{n}", line, ""


def search(root, entries, query, kind):
    words = terms(query)

    if not words:
        raise ValueError("search requires a nonempty query")

    results = []

    for id_, row in entries.items():
        if kind and kind != row["kind"]:
            continue

        label = " ".join((id_, row["file"], row.get("heading", ""), *row.get("aliases", [])))

        if matches(words, label + "\n" + row["body"]):
            score = sum(w in label.casefold() for w in words)
            results.append((score, f"{id_} | {location(row)} | {row.get('heading', row['file'])}"))

    for category, rows in (("layout", layout_rows), ("journey", journey_rows)):
        if kind and kind != category:
            continue

        for loc, line, context in rows(root):
            if matches(words, line + " " + context):
                score = sum(w in line.casefold() for w in words)
                results.append((score, f"{loc} | {context + ' > ' if context else ''}{line}"))

    return [text for _, text in sorted(results, key=lambda x: -x[0])]


def derive_entries(root, entries):
    # Sections of behavior/trace contracts missing from the index get a derived entry
    # (id derived.<file>.<slug>), so the index never goes stale on new headings.
    for path in sorted((root / "docs/behavior").glob("behavior-*.md")) + [
        root / "docs/performance" / f for f in ("trace-contract.md", "trace-resources.md")
    ]:
        file = path.relative_to(root).as_posix()
        rows = [r for r in entries.values() if r["file"] == file]

        if any("heading" not in r for r in rows):
            continue

        lines = path.read_text(encoding="utf-8").splitlines()
        hs = list(headings(lines))
        known = {r["heading"] for r in rows}

        for n, (start, name) in enumerate(hs):
            if name in known:
                continue

            end = hs[n + 1][0] if n + 1 < len(hs) else len(lines)
            slug = re.sub(r"[^a-z0-9]+", "-", name.lower()).strip("-")
            id_ = f"derived.{path.stem.removeprefix('behavior-')}.{slug}"
            kind = "spec" if path.name.startswith("behavior-") else "trace"
            body = "\n".join(lines[start:end]).rstrip() + "\n"
            entries[id_] = {
                "kind": kind,
                "file": file,
                "heading": name,
                "start": start + 1,
                "end": end,
                "body": body,
            }


def check_index():
    return read_index(ROOT)


def check_coverage(root, entries):
    return len(entries)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="command", required=True)
    sub.add_parser("check")

    for command in ("list", "search"):
        p = sub.add_parser(command)
        p.add_argument("--kind", choices=KINDS)

        if command == "search":
            p.add_argument("query")
            p.add_argument("--limit", type=int, default=12)
            p.add_argument("--offset", type=int, default=0)

    p = sub.add_parser("show")
    p.add_argument("ids", nargs="+")
    p.add_argument("--known", type=Path, help="manifest ONLY for exact context still retained")
    p.add_argument(
        "--write-manifest", type=Path, help="new file in your private evidence directory"
    )
    p = sub.add_parser("gates", help="advisory policy for explicitly selected change types")
    p.add_argument("changes", nargs="+", choices=tuple(GATES))
    args = parser.parse_args()

    try:
        entries = read_index(ROOT)

        if args.command == "check":
            print(f"Context index valid: {check_coverage(ROOT, entries)} contracts")
        elif args.command == "list":
            for id_, row in entries.items():
                if not args.kind or row["kind"] == args.kind:
                    print(f"{id_} | {row['kind']} | {location(row)}")
        elif args.command == "search":
            if not 1 <= args.limit <= 100 or args.offset < 0:
                raise ValueError("limit must be 1..100 and offset >= 0")

            results = search(ROOT, entries, args.query, args.kind)
            first = args.offset + 1 if args.offset < len(results) else 0
            last = min(args.offset + args.limit, len(results))
            print(f"{len(results)} matches; pointers only. Showing {first}–{last}.")
            print("\n".join(results[args.offset : args.offset + args.limit]))

            if not results:
                print("Use broader terms or existing lookup tools; absence is not evidence.")
        elif args.command == "gates":
            print("Advisory only: retain exact assigned gates and role/owner authority.")
            show(
                entries,
                [
                    "verification.gates",
                    *dict.fromkeys(id_ for kind in args.changes for id_ in GATES[kind]),
                ],
            )
        else:
            known = {}

            if args.known:
                raw = json.loads(
                    args.known.read_text(encoding="utf-8"), object_pairs_hook=unique_keys
                )

                if raw.get("version") != 1 or not isinstance(raw.get("contracts"), dict):
                    raise ValueError("invalid manifest")

                known = raw["contracts"]

            manifest = show(entries, args.ids, known)

            if args.write_manifest:
                with args.write_manifest.open("x", encoding="utf-8") as f:
                    json.dump(manifest, f, indent=2)
                    f.write("\n")
    except (OSError, ValueError, KeyError, TypeError) as exc:
        parser.exit(2, f"task-context: {exc}\n")


if __name__ == "__main__":
    main()
