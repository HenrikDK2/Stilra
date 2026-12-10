"""ctx query commands: find, show, outline, impact. Each returns text; the CLI prints it.

Every symbol line carries `path:start-end`, so the authoritative source is one
`scripts/dev/read.py path:start-end` (or `ctx show`) away.
"""

import re

from ctx_rank import rank

SIG, DOC = 96, 64
PER_FILE = 2


def short(text, width):
    return text if len(text) <= width else text[: width - 1] + "…"


def qualified(item):
    return (
        f"{item[2]}::{item[1]}"
        if item[2] and item[0] not in {"impl"} and not item[0].startswith("h")
        else item[1]
    )


def symbol_line(view, fid, item, indent="  "):
    sig = short(item[6] or item[1], SIG)
    doc = f" · {short(item[7], DOC)}" if item[7] else ""

    return f"{indent}{item[3]}-{item[5]} {sig}{doc}"


def find(view, text, history=None, limit=10, params=None):
    files, symbols = rank(view, text, history, params, limit)

    if not files:
        return "no matches", files, symbols

    by_file, rest = {}, []
    top_paths = {path for path, _ in files[:limit]}

    for fid, index, _ in symbols[: limit * 6]:
        path = view.paths[fid]
        item = view.items(fid)[index]

        if path in top_paths:
            if len(by_file.setdefault(path, [])) < PER_FILE and item[0] != "impl":
                by_file[path].append(item)
        elif len(rest) < 5 and item[0] != "impl":
            rest.append((fid, item))

    lines = []

    for path, _ in files[:limit]:
        fid = view.fid[path]
        crate = view.crate_of(path)
        lines.append(f"{path} {view.lines(fid)}L{' ' + crate if crate else ''}")
        lines += [symbol_line(view, fid, item) for item in by_file.get(path, [])]

    if rest:
        lines.append("other symbols:")
        lines += [f"  {view.paths[fid]}:" + symbol_line(view, fid, item, "") for fid, item in rest]

    return "\n".join(lines), files, symbols


def read_lines(view, path):
    return view.text_of(path).splitlines()


def show(view, name, max_lines=160):
    found = view.find_symbol(name)

    if not found:
        return f"no symbol {name!r}; try `ctx find {name}`", 1

    out = []

    for fid, index in found[:3]:
        path, items = view.paths[fid], view.items(fid)
        item = items[index]
        lines = read_lines(view, path)
        start, end = item[4], min(item[5], item[4] + max_lines - 1)
        out.append(f"== {path}:{item[4]}-{item[5]} {view.crate_of(path) or ''}".rstrip())
        out += [f"{n:>5}  {lines[n - 1]}" for n in range(start, min(end, len(lines)) + 1)]

        if item[5] > end:
            out.append(
                f"  … {item[5] - end} more lines: scripts/dev/read.py {path}:{end + 1}-{item[5]}"
            )

        out += neighbours(view, fid, index, lines)

    if len(found) > 3:
        out.append(
            f"+{len(found) - 3} more definitions: "
            + ", ".join(f"{view.paths[f]}:{view.items(f)[i][3]}" for f, i in found[3:8])
        )

    return "\n".join(out), 0


def neighbours(view, fid, index, lines):
    items, item = view.items(fid), view.items(fid)[index]
    out = []
    owner = [
        x
        for x in items
        if x[1] == item[2] and x[0] in {"impl", "trait", "mod", "class"} and x[4] <= item[3] <= x[5]
    ]

    if owner:
        out.append(f"in: {owner[0][3]} {short(owner[0][6], SIG)}")

    siblings = [
        x for x in items if x[2] == item[2] and x is not item and x[0] != "impl" and x[1] != item[1]
    ][:10]

    if siblings:
        out.append("siblings:")
        out += [symbol_line(view, fid, x) for x in siblings]

    body = " ".join(lines[item[3] : item[5]])
    called = []

    for ident in dict.fromkeys(re.findall(r"\b([A-Za-z_]\w{2,})\s*(?:\(|::|\{|!)", body)):
        if ident == item[1] or len(called) >= 8:
            continue

        defs = view.find_symbol(ident)
        defs = sorted(
            defs,
            key=lambda d: (
                d[0] != fid,
                view.crate_of(view.paths[d[0]]) != view.crate_of(view.paths[fid]),
                d,
            ),
        )

        if defs:
            dfid, dindex = defs[0]
            target = view.items(dfid)[dindex]

            if target[0] not in {"impl", "mod"}:
                called.append(f"  {view.paths[dfid]}:{target[3]} {short(target[6], SIG)}")

    if called:
        out.append("uses:")
        out += called

    return out


def outline(view, target, limit=6144):
    fids = [view.fid[target]] if target in view.fid else []

    if not fids:
        crate = view.crates.get(target)
        prefix = (crate[0] if crate else target.rstrip("/")) + "/"
        fids = [fid for fid, path in enumerate(view.paths) if path.startswith(prefix)]

    if not fids:
        return f"no indexed file, directory or crate {target!r}", 1

    out, used = [], 0
    whole = len(fids) == 1

    for fid in fids:
        rows = [f"{view.paths[fid]} {view.lines(fid)}L"]

        for item in view.items(fid):
            public = item[6].startswith("pub") or not item[6].startswith(
                ("fn", "struct", "enum", "const", "static", "type", "trait")
            )

            if whole or (public and not item[8] and item[0] != "impl"):
                depth = "    " if item[2] else "  "
                rows.append(symbol_line(view, fid, item, depth))

        block = "\n".join(rows)

        if used + len(block) > limit:
            out.append(f"… {len(fids) - fids.index(fid)} more files: `ctx outline <file>`")
            break

        out.append(block)
        used += len(block) + 1

    return "\n".join(out), 0


def enclosing(items, line):
    best = None

    for item in items:
        if (
            item[4] <= line <= item[5]
            and item[0] not in {"impl"}
            and (best is None or item[5] - item[4] < best[5] - best[4])
        ):
            best = item

    return best
