"""Deterministic hybrid ranking for ctx: BM25F over fielded terms, then structural reranks.

file score = BM25(path, symbol names, docs, body)                         (lexical)
           + SYMBOL x best symbol BM25 in the file                         (structure)
           + COCHANGE x sum over top seeds of seed score x P(file | seed)  (git history)
           + CHURN x log(1 + recent changes)                               (git history)
symbol score = BM25(name, parent, doc) + FILE x normalised file score

No inference: every number is a count from the index or git, so equal inputs give equal output.
"""

import math

from ctx_terms import query_terms, split

# Tuned by `ctx bench --grid --code` on the tune split only (200 older code commits).
DEFAULTS = {
    "k1": 1.2,
    "b": 0.75,
    "symbol": 0.25,
    "cochange": 0.3,
    "seeds": 5,
    "churn": 0.8,
    "file": 3.0,
    "coverage": 0.0,
    "span": 1.0,
    "span_files": 5,
}
CONTAINERS = {"impl", "mod", "trait", "class"}


def bm25(postings, total, lens, avg, k1, b):
    """{key: score} for [(term, [(key, weight)])] with per-key length LENS(key)."""
    scores, hits = {}, {}

    for _, plist in postings:
        if not plist:
            continue

        idf = math.log(1 + (total - len(plist) + 0.5) / (len(plist) + 0.5))

        for key, weight in plist:
            norm = weight / (weight + k1 * (1 - b + b * lens(key) / avg))
            scores[key] = scores.get(key, 0.0) + idf * norm * (k1 + 1)
            hits[key] = hits.get(key, 0) + 1

    return scores, hits


def rank(view, text, history=None, params=None, limit=10):
    """(files [(path, score)], symbols [(fid, index, score)]) best first."""
    p = dict(DEFAULTS, **(params or {}))
    terms = query_terms(text)

    if not terms:
        return [], []

    total = len(view.paths)
    file_post = [(t, view.postings(t)) for t in terms]
    base, hits = bm25(file_post, total, lambda fid: view.lens[fid], view.avg, p["k1"], p["b"])

    for fid in base:
        base[fid] *= 1 + p["coverage"] * (hits[fid] - 1) / max(1, len(terms) - 1)

    sym_post = [(t, [((fid, index), w) for fid, index, w in view.spostings(t)]) for t in terms]
    slens = {}

    for _, plist in sym_post:
        for key, weight in plist:
            slens[key] = slens.get(key, 0.0) + weight

    sym, _ = bm25(
        sym_post,
        max(1, len(slens)) * 4,
        lambda key: max(slens[key], 3.0),
        view.data["slen"],
        p["k1"],
        0.3,
    )

    best_sym = {}

    for (fid, _), score in sym.items():
        best_sym[fid] = max(best_sym.get(fid, 0.0), score)

    scores = dict(base)

    for fid, score in best_sym.items():
        scores[fid] = scores.get(fid, 0.0) + p["symbol"] * score

    if history is not None:
        rerank(view, scores, history, p)

    files = sorted(scores.items(), key=lambda kv: (-kv[1], view.paths[kv[0]]))
    top = files[0][1] if files else 1.0
    norm = {fid: score / top for fid, score in files[: limit * 5]}
    idf = {t: math.log(1 + (total - len(pl) + 0.5) / (len(pl) + 0.5)) for t, pl in file_post if pl}
    spans = (
        span_scores(view, [fid for fid, _ in files[: int(p["span_files"])]], idf, p)
        if p["span"]
        else {}
    )
    keys = set(sym) | set(spans)
    symbols = [
        (
            fid,
            index,
            sym.get((fid, index), 0.0)
            + p["span"] * spans.get((fid, index), 0.0)
            + p["file"] * norm.get(fid, 0.0),
        )
        for fid, index in keys
        if view.items(fid)[index][0] not in CONTAINERS
    ]
    symbols.sort(key=lambda row: (-row[2], view.paths[row[0]], row[1]))

    return [(view.paths[fid], score) for fid, score in files], symbols


def split_lines(view, fid):
    """Normalised words per line of a file, memoised on the view."""
    cache = view.__dict__.setdefault("_split", {})

    if fid not in cache:
        cache[fid] = [split(line) for line in view.text_of(view.paths[fid]).splitlines()]

    return cache[fid]


def span_scores(view, fids, idf, p):
    """BM25 of query terms inside each item's own line span, for the top files."""
    found = {}

    for fid in fids:
        items = view.items(fid)

        if not items:
            continue

        cumulative = {t: [0] for t in idf}

        for words in split_lines(view, fid):
            for term, running in cumulative.items():
                running.append(running[-1] + words.count(term))

        size = len(next(iter(cumulative.values()))) - 1 if cumulative else 0
        leaves = [
            (i, it) for i, it in enumerate(items) if it[0] not in CONTAINERS and it[4] <= size
        ]
        avg = sum(it[5] - it[4] + 1 for _, it in leaves) / max(1, len(leaves))

        for index, item in leaves:
            start, end = item[4] - 1, min(item[5], size)
            length = end - start
            total = 0.0

            for term, running in cumulative.items():
                count = running[end] - running[start]

                if count:
                    total += (
                        idf[term]
                        * count
                        * (p["k1"] + 1)
                        / (count + p["k1"] * (1 - 0.75 + 0.75 * length / avg))
                    )

            if total:
                found[(fid, index)] = total

    return found


def rerank(view, scores, history, p):
    seeds = sorted(scores.items(), key=lambda kv: (-kv[1], kv[0]))[: int(p["seeds"])]
    top = seeds[0][1] if seeds else 1.0
    bonus = {}

    for fid, score in seeds:
        for other, confidence in history.neighbours(view.paths[fid]):
            ofid = view.fid.get(other)

            if ofid is not None:
                bonus[ofid] = (
                    bonus.get(ofid, 0.0) + p["cochange"] * (score / top) * confidence * top
                )

    for fid, extra in bonus.items():
        scores[fid] = scores.get(fid, 0.0) + extra

    recent = history.recent()

    if p["churn"]:
        for fid in list(scores):
            scores[fid] += p["churn"] * math.log1p(recent.get(view.paths[fid], 0)) * (top / 10)
