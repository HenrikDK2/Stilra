#!/usr/bin/env python3
"""Fail when UI component code appears outside its home, libs/toolkit/ui (widgets).

One component library serves every surface (docs/architecture/design-language.md, Reuse).
Surfaces under packages/** and libs/facade/** compose `stilra_ui::widgets` and paint text
and separators through `Brush`; they do not build components of their own.

A component, operationally, is code outside the ui crate that either
  primitive  calls a low-level shape primitive on a painter: `painter.` or `ui.` followed by
             fill|ring|line|glyph|file_symbol|file_icon|hover|focus_ring|focus_ring_gap(
             (so `brush.painter.fill(` too);
  text       lays out glyphs by hand: `brush.text.label(` or `.ink_bounds(` (measure and wrap
             for sizing are fine);
  shadow     declares its own `struct Painter` or `struct Brush` beside the ui ones;
  component  declares a struct or enum next to a `fn paint*(&self, .. Brush|Painter ..)`
             and a hover/pressed/focused bool field (state a ui widget would own);
Thin adaptors, whose paint code only calls ui widgets or `brush.label*`/`separator`, match
none of these. Compositor chrome drawn on the GPU (packages/wm/wm) and tests are exempt.

scripts/checks/ui-home-baseline lists what the consolidation left, one `path|kind|count|reason`
per line. It may only shrink: a new file or a larger count fails, and an entry whose count
dropped or vanished is stale and must be lowered or removed. Fix a failure by moving the
code into libs/toolkit/ui/src/widgets and reusing it (`just ui-catalog` lists the widgets,
generated from the docs in widgets/mod.rs).
"""

from pathlib import Path
import re
import subprocess
import sys

BASELINE = Path("scripts/checks/ui-home-baseline")
HOME = "libs/toolkit/ui/src/widgets"
SCOPE = ["packages/**/*.rs", "libs/facade/**/*.rs"]
EXEMPT = ("packages/wm/wm/",)
TESTS = re.compile(r"(/tests?/|/benches/|/examples/|test[a-z_]*\.rs$|_tests?\.rs$)")
MENTIONS = r"\b(Painter|Brush)\b"

PRIMITIVE = re.compile(
    r"\b(?:painter|ui)\s*\.\s*(?:fill|ring|line|glyph|file_symbol|file_icon|hover|focus_ring"
    r"|focus_ring_gap)\("
)
TEXT = re.compile(r"\b(?:brush|painter)\s*\.\s*text\s*\.\s*label\(|\.ink_bounds\(")
SHADOW = re.compile(r"^\s*(?:pub(?:\([a-z]+\))?\s+)?struct\s+(?:Painter|Brush)\b", re.M)
TYPE = re.compile(r"^\s*(?:pub(?:\([a-z]+\))?\s+)?(?:struct|enum)\s+\w+", re.M)
PAINT_FN = re.compile(
    r"fn\s+paint\w*\s*(?:<[^>]*>)?\(\s*&(?:mut\s+)?self[^)]*\b(?:Brush|Painter)\b", re.S
)
STATE = re.compile(
    r"\b(?:struct\s+\w+(?:<[^>{]*>)?\s*\{|enum\s+\w+(?:<[^>{]*>)?\s*\{)[^}]*?"
    r"\b(?:hover(?:ed)?|pressed|focused|active)\s*:\s*bool"
)

MESSAGE = {
    "primitive": "paints with low-level painter primitives ({n}x)",
    "text": "lays out glyphs by hand ({n}x)",
    "shadow": "declares its own Painter/Brush type ({n}x)",
    "component": "defines a painted component ({n} type(s) with paint code)",
}


def candidates():
    result = subprocess.run(
        ["git", "grep", "--untracked", "-lE", MENTIONS, "--", *SCOPE],
        capture_output=True,
        text=True,
        check=False,
    )

    if result.returncode not in (0, 1):
        raise RuntimeError(result.stderr.strip())

    return sorted(
        name
        for name in result.stdout.split()
        if not name.startswith(EXEMPT) and not TESTS.search(name)
    )


def inspect(text):
    """Return {kind: count} for one source file."""
    found = {
        "primitive": len(PRIMITIVE.findall(text)),
        "text": len(TEXT.findall(text)),
        "shadow": len(SHADOW.findall(text)),
    }
    types = len(TYPE.findall(text))

    if types and PAINT_FN.search(text) and STATE.search(text):
        found["component"] = types

    return {kind: count for kind, count in found.items() if count}


def scan(cache=None):
    names = candidates()

    def read(path):
        return inspect(Path(path).read_text(encoding="utf-8", errors="replace"))

    if cache is None:
        return {name: read(name) for name in names}

    paths = [Path(name) for name in names]
    found = cache.per_file("ui-home", paths, cache.version("check-ui-home.py"), read)

    return {str(path): kinds for path, kinds in found.items()}


def baseline():
    entries = {}

    for line in BASELINE.read_text().splitlines():
        if line.strip() and not line.startswith("#"):
            path, kind, count, reason = (part.strip() for part in line.split("|", 3))
            entries[path, kind] = (int(count), reason)

    return entries


def problems(found, listed):
    issues = []
    seen = set()

    for path, kinds in sorted(found.items()):
        for kind, count in sorted(kinds.items()):
            seen.add((path, kind))
            allowed = listed.get((path, kind), (0, ""))[0]

            if count > allowed:
                detail = MESSAGE[kind].format(n=count)
                issues.append(
                    f"{path}: {detail}; allowed {allowed}. UI components live in {HOME}: "
                    "reuse a widget (`just ui-catalog`) or add the widget there"
                )

    for (path, kind), (count, _) in sorted(listed.items()):
        have = found.get(path, {}).get(kind, 0)

        if have < count:
            issues.append(
                f"{path}: {kind} baseline is stale (now {have}, listed {count}); "
                f"lower or remove it in {BASELINE}"
            )

    return issues


def catalog():
    """Print the exported widgets with their one-line docs from widgets/mod.rs."""
    text = (Path(HOME) / "mod.rs").read_text(encoding="utf-8")
    exports = re.finditer(r"((?:^///.*\n)+)(?:^#\[.*\]\n)*^pub use ([^;]*);", text, re.M)

    for match in exports:
        doc = " ".join(line[3:].strip() for line in match.group(1).splitlines())
        names = re.sub(r"\s+", " ", match.group(2).split("::", 1)[1]).strip("{} ")
        print(f"{doc}\n    {names}")


def main(cache=None):
    issues = problems(scan(cache), baseline())

    for issue in issues:
        print(f"ui home: {issue}")

    return 1 if issues else 0


if __name__ == "__main__":
    if "--catalog" in sys.argv:
        catalog()
        sys.exit(0)

    sys.exit(main())
