"""`ctx pack`: the most useful code for a task under a token budget, chosen greedily.

Candidates come from `ctx_rank.rank`: symbol bodies, symbol references (`path:start-end` plus
signature) and file headers. Each has a cost (estimated tokens) and a gain:

    gain = relevance x (FLOOR + (1 - FLOOR) x share of query terms it newly covers)
                     x DECAY ^ (units already taken from the same file)

The loop takes the best gain per token that still fits, so a long body whose terms are already
covered loses to a one-line reference: the reference costs a few tokens and the body stays one
`ctx show` away. Deterministic: ties break on path and line.
"""

from ctx_cmds import read_lines, short
from ctx_rank import rank
from ctx_terms import query_terms, split, tokens_of

FLOOR, DECAY = 0.35, 0.6
REF_SHARE = 0.3  # a reference carries this share of its symbol's relevance
MAX_BODY = 80  # lines; longer bodies are only referenced
CANDIDATES = 24


def candidates(view, files, symbols, terms):
    top = symbols[0][2] if symbols else 1.0
    units = []

    for fid, index, score in symbols[:CANDIDATES]:
        path, item = view.paths[fid], view.items(fid)[index]

        if item[0] in {"impl", "mod"}:
            continue

        rel = score / top
        ref = f"{path}:{item[4]}-{item[5]} {short(item[6] or item[1], 110)}"
        covers = set(split(item[1] + " " + item[2] + " " + item[7])) & set(terms)
        units.append(
            {
                "kind": "ref",
                "key": (path, item[3]),
                "text": ref,
                "rel": rel * REF_SHARE,
                "covers": covers,
                "path": path,
            }
        )
        span = item[5] - item[4] + 1

        if span <= MAX_BODY:
            lines = read_lines(view, path)[item[4] - 1 : item[5]]
            body = "\n".join(
                [f"== {path}:{item[4]}-{item[5]}"]
                + [f"{item[4] + n:>5}  {text}" for n, text in enumerate(lines)]
            )
            covers_body = set(split(body)) & set(terms)
            units.append(
                {
                    "kind": "body",
                    "key": (path, item[3]),
                    "text": body,
                    "rel": rel,
                    "covers": covers_body,
                    "path": path,
                }
            )

    ftop = files[0][1] if files else 1.0

    for path, score in files[:10]:
        fid = view.fid[path]
        head = f"{path} {view.lines(fid)}L {view.crate_of(path) or ''}".rstrip()
        units.append(
            {
                "kind": "file",
                "key": (path, 0),
                "text": head,
                "rel": 0.5 * score / ftop,
                "covers": set(split(path)) & set(terms),
                "path": path,
            }
        )

    return units


def select(units, terms, budget):
    chosen, covered, per_file, used = [], set(), {}, 0
    keys_with_body = set()
    pool = list(units)

    while pool:
        best, best_ratio = None, 0.0

        for unit in pool:
            cost = max(4, tokens_of(unit["text"]))

            if used + cost > budget or (unit["kind"] == "ref" and unit["key"] in keys_with_body):
                continue

            fresh = len(unit["covers"] - covered) / max(1, len(terms))
            gain = (
                unit["rel"] * (FLOOR + (1 - FLOOR) * fresh) * DECAY ** per_file.get(unit["path"], 0)
            )
            ratio = gain / cost

            if ratio > best_ratio or best is None and ratio > 0:
                best, best_ratio = unit, ratio

        if best is None:
            break

        pool.remove(best)

        if best["kind"] == "body":
            keys_with_body.add(best["key"])
            chosen = [u for u in chosen if not (u["kind"] == "ref" and u["key"] == best["key"])]

        chosen.append(best)
        covered |= best["covers"]
        per_file[best["path"]] = per_file.get(best["path"], 0) + 1
        used = sum(max(4, tokens_of(u["text"])) for u in chosen)

    return chosen


def pack(view, text, budget=2000, history=None, params=None):
    terms = query_terms(text)
    files, symbols = rank(view, text, history, params, 10)

    if not files:
        return "no matches", []

    chosen = select(candidates(view, files, symbols, terms), terms, budget)
    out = []
    order = {"file": 0, "body": 1, "ref": 2}
    titles = {
        "file": "## Files",
        "body": "## Code",
        "ref": "## References (ctx show NAME or read.py PATH:A-B)",
    }

    for kind in sorted(order, key=order.get):
        part = sorted((u for u in chosen if u["kind"] == kind), key=lambda u: (-u["rel"], u["key"]))

        if part:
            out.append(titles[kind])
            out += [u["text"] for u in part]

    return "\n".join(out), chosen
