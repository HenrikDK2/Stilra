"""`ctx impact`: what a change to a symbol or file reaches, from the index alone.

Symbol: its definitions, then every reference site resolved to the enclosing item, split into
code and tests and restricted to crates that can see the definition (the defining crate and its
reverse dependencies). File: the names it defines that other files use, its reverse crate
dependencies and git co-change partners. Both end with the crates to test and the journey cases
`scripts/journey/journey_paths.py` selects for the touched paths.
"""

import re
import subprocess
import sys

from ctx_cmds import enclosing, qualified, read_lines, short

MAX_SITES = 24


def reverse_deps(view, names):
    closure, grown = set(names), True

    while grown:
        grown = False

        for name, (_, deps) in view.crates.items():
            if name not in closure and closure & set(deps):
                closure.add(name)
                grown = True

    return closure


def is_test(path, item):
    return bool(item and item[8]) or "/tests/" in path or path.rsplit("/", 1)[-1].startswith("test")


def sites(view, name, def_fids):
    """[(path, line, enclosing item or None)] naming NAME as a word, definitions excluded."""
    crates = {view.crate_of(view.paths[fid]) for fid in def_fids}
    visible = reverse_deps(view, crates - {None}) | {None}
    word = re.compile(r"\b%s\b" % re.escape(name))
    found = []

    for fid in view.referencing(name):
        path = view.paths[fid]

        if view.crate_of(path) not in visible and path.endswith(".rs"):
            continue

        items = view.items(fid)

        for number, text in enumerate(read_lines(view, path), 1):
            stripped = text.lstrip()

            if (
                not word.search(text)
                or stripped.startswith(("//", "#"))
                and not path.endswith(".rs")
            ):
                continue

            item = enclosing(items, number)

            if item and item[1] == name and item[3] == number:
                continue

            found.append((path, number, item))

    return found


def start_journeys(view, paths):
    """Start journey selection in the background (it costs ~200 ms); pass to `journeys`."""
    script = view.root / "scripts/journey/journey_paths.py"

    if not script.exists() or not paths:
        return None

    command = [sys.executable, str(script), *sorted(paths)]

    try:
        return subprocess.Popen(
            command, cwd=view.root, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True
        )
    except OSError:
        return None


def journeys(process):
    try:
        out, _ = process.communicate(timeout=60)
    except subprocess.TimeoutExpired:
        process.kill()
        return "journeys: unavailable"

    cases = out.split()
    shown = " ".join(cases[:12]) + (f" +{len(cases) - 12}" if len(cases) > 12 else "")

    return f"journeys ({len(cases)}): {shown or 'none'}"


def checks(view, paths, process):
    crates = sorted({view.crate_of(p) for p in paths} - {None})
    out = []

    if crates:
        out.append("test-crates " + " ".join(f"-p {c}" for c in crates))

    if process is not None:
        out.append(journeys(process))

    return out


def symbol_impact(view, name):
    defs = view.find_symbol(name)

    if not defs:
        return None

    leaf = name.rsplit("::", 1)[-1].rsplit(":", 1)[-1]
    out = ["defined:"]

    for fid, index in defs[:6]:
        item = view.items(fid)[index]
        out.append(f"  {view.paths[fid]}:{item[3]} {short(item[6], 96)}")

    # Journey selection follows reverse dependencies itself, so the definitions suffice.
    process = start_journeys(view, {view.paths[fid] for fid, _ in defs})
    found = sites(view, leaf, {fid for fid, _ in defs})
    groups = {"callers": {}, "tests": {}}

    for path, line, item in found:
        key = (path, qualified(item) if item else "<top level>")
        group = groups["tests" if is_test(path, item) else "callers"]
        group.setdefault(key, []).append(line)

    for title, group in groups.items():
        files = {path for path, _ in group}
        out.append(f"{title} ({len(group)} items in {len(files)} files):")

        for (path, owner), lines in sorted(group.items())[:MAX_SITES]:
            out.append(
                f"  {path}:{lines[0]} {owner}" + (f" (+{len(lines) - 1})" if len(lines) > 1 else "")
            )

        if len(group) > MAX_SITES:
            out.append(f"  … {len(group) - MAX_SITES} more")

    touched = {view.paths[fid] for fid, _ in defs} | {path for path, _, _ in found}

    return out + checks(view, touched, process)


def file_impact(view, path, history=None):
    fid = view.fid[path]
    crate = view.crate_of(path)
    out = [f"{path} {view.lines(fid)}L {crate or ''}".rstrip()]
    process = start_journeys(view, {path})
    users = {}
    # A Python module is used only where its module name appears; a Rust file only from
    # crates that can see it.
    stem = path.rsplit("/", 1)[-1].rsplit(".", 1)[0]
    allowed = set(view.referencing(stem)) if path.endswith(".py") else None
    visible = reverse_deps(view, {crate}) if crate else None

    for item in view.items(fid):
        if item[0] in {"impl", "mod"} or item[8] or len(item[1]) < 4:
            continue

        for other in view.referencing(item[1]):
            opath = view.paths[other]

            if other == fid or allowed is not None and other not in allowed:
                continue

            if (
                visible is not None
                and opath.endswith(".rs")
                and view.crate_of(opath) not in visible
            ):
                continue

            users.setdefault(opath, set()).add(item[1])

    ranked = sorted(users.items(), key=lambda kv: (-len(kv[1]), kv[0]))
    out.append(f"used by ({len(ranked)} files):")
    out += [f"  {p}: {' '.join(sorted(names)[:6])}" for p, names in ranked[:MAX_SITES]]

    if crate:
        dependents = sorted(reverse_deps(view, {crate}) - {crate})
        out.append(f"dependent crates ({len(dependents)}): {' '.join(dependents[:20])}")

    if history is not None:
        partners = [f"{p} {c:.0%}" for p, c in history.neighbours(path, 8) if p in view.fid]
        out.append("co-changes with: " + (", ".join(partners) or "none"))

    return out + checks(view, {path}, process)


def impact(view, target, history=None):
    if target in view.fid:
        return "\n".join(file_impact(view, target, history)), 0

    lines = symbol_impact(view, target)

    if lines is None:
        return f"no symbol or file {target!r}; try `ctx find {target}`", 1

    return "\n".join(lines), 0
