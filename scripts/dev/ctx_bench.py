"""`ctx bench`: retrieval quality and cost over real history, without any model inference.

Query = commit subject of each of the last N non-merge commits on REF; relevant = the indexable
files (and items) the commit modified, judged on the tree before it. The first `--tune`
commits (oldest) tune the query-time weights by coordinate ascent; the rest are held out and
reported once. Baseline: `git grep -n -i -F` over the same tree for the subject's words, ranked
by distinct words matched then hit lines; its cost is the grep output plus whole-file reads.

Prints one table and writes `.target/ctx/bench.json`.
"""

import json
import statistics
import subprocess
import time

from ctx_bench_cases import CaseBuilder
from ctx_cmds import find
from ctx_history import CoChange, commits as history_commits
from ctx_index import git
from ctx_pack import pack
from ctx_parse import indexable
from ctx_rank import DEFAULTS, rank
from ctx_terms import tokens_of

K = 10
GRID = {
    "cochange": [0.0, 0.3, 0.6, 1.0, 1.5],
    "churn": [0.0, 0.1, 0.2, 0.4, 0.8],
    "symbol": [0.0, 0.25, 0.5, 1.0],
    "b": [0.3, 0.45, 0.6, 0.75],
    "coverage": [0.0, 0.5, 1.0, 2.0],
    "seeds": [3, 5, 8, 12],
    "file": [0.5, 1.5, 3.0],
    "span": [0.0, 0.25, 0.5, 1.0, 2.0],
    "span_files": [5, 12, 20],
}


def code_change(files):
    """A commit that edits code: some indexable file outside `.agents/` and `docs/`."""
    return any(
        indexable(f) and not f.startswith((".agents/", "docs/")) and not f.endswith(".md")
        for f in files
    )


def evaluated(root, ref, count, code_only=False):
    out = git(
        root,
        "log",
        "--no-merges",
        "--no-renames",
        "--format=%x01%H%x09%P%x09%s",
        "--name-only",
        ref,
    )
    rows = []

    for block in out.split("\x01")[1:]:
        head, *files = [line for line in block.splitlines() if line.strip()]
        sha, parents, subject = (head.split("\t", 2) + ["", ""])[:3]

        if parents and not subject.startswith("Merge ") and (not code_only or code_change(files)):
            rows.append((sha, parents.split()[0], subject))

        if len(rows) == count:
            break

    return rows[::-1]


def build_cases(root, ref, count, code_only=False):
    chosen = evaluated(root, ref, count, code_only)
    wanted = {sha: (parent, subject) for sha, parent, subject in chosen}
    order = [sha for sha, _, _ in chosen]
    out = git(root, "log", "--no-merges", "--no-renames", "--format=%x01%H", "--name-only", ref)
    stream = []

    for block in out.split("\x01")[1:]:
        lines = [line for line in block.splitlines() if line.strip()]
        stream.append((lines[0], lines[1:]))

    stream.reverse()
    live, builder, cases = CoChange(), CaseBuilder(root), {}

    for sha, files in stream:
        if sha in wanted:
            parent, subject = wanted[sha]
            cases[sha] = builder.build(sha, parent, subject, live, lambda v, s, h: rank(v, s, h))

            if code_only:
                case = cases[sha]
                case["truth"] = {p for p in case["truth"] if not p.startswith(".agents/")}
                case["symbols"] = {s for s in case["symbols"] if s[0] in case["truth"]}

        live.add(files)

    builder.blobs.flush()

    return [cases[sha] for sha in order if sha in cases]


def recall(found, truth):
    return len(set(found) & truth) / len(truth) if truth else None


def score(cases, params):
    rows = []

    for case in cases:
        files, symbols = rank(case["view"], case["subject"], case["history"], params, K)
        top = [path for path, _ in files[:K]]
        view = case["view"]
        sym = [
            (view.paths[f], view.items(f)[i][3])
            for f, i, _ in symbols
            if view.items(f)[i][0] not in {"impl", "mod"}
        ][:K]
        rows.append(
            {
                "files": recall(top, case["truth"]),
                "symbols": recall(sym, case["symbols"]),
                "hit": bool(set(top) & case["truth"]),
            }
        )

    return rows


def objective(rows):
    files = [r["files"] for r in rows if r["files"] is not None]
    symbols = [r["symbols"] for r in rows if r["symbols"] is not None]

    return statistics.mean(files or [0]) + 0.5 * statistics.mean(symbols or [0])


def tune(cases):
    params, best = dict(DEFAULTS), objective(score(cases, DEFAULTS))

    for _ in range(2):
        for name, values in GRID.items():
            for value in values:
                trial = dict(params, **{name: value})
                got = objective(score(cases, trial))

                if got > best + 1e-9:
                    params, best = trial, got

    return params, best


def ablation(cases, params):
    """Mean recall@10 files per signal set, plus a history-only baseline (recent churn)."""

    def mean_files(trial):
        values = [r["files"] for r in score(cases, trial) if r["files"] is not None]
        return round(statistics.mean(values), 3) if values else 0.0

    lexical = dict(params, symbol=0.0, cochange=0.0, churn=0.0)
    churn_only = []

    for case in cases:
        counts = case["history"].recent()
        top = sorted((p for p in counts if p in case["view"].fid), key=lambda p: (-counts[p], p))[
            :K
        ]

        if case["truth"]:
            churn_only.append(recall(top, case["truth"]))

    return {
        "bm25f": mean_files(lexical),
        "+symbols": mean_files(dict(lexical, symbol=params["symbol"] or 0.5)),
        "+cochange": mean_files(dict(params, churn=0.0)),
        "full": mean_files(params),
        "churn only": round(statistics.mean(churn_only), 3) if churn_only else 0.0,
    }


def sizes(root, shas):
    request = "".join(s + "\n" for s in shas).encode()
    out = subprocess.run(
        ["git", "cat-file", "--batch-check=%(objectsize)"],
        cwd=root,
        input=request,
        capture_output=True,
        check=False,
    ).stdout

    return [int(x) for x in out.split() if x.isdigit()]


def report(root, cases, params, budget):
    rows = []

    for case in cases:
        view, truth = case["view"], case["truth"]
        text, files, symbols = find(view, case["subject"], case["history"], K, params)
        packed, chosen = pack(view, case["subject"], budget, case["history"], params)
        top = [p for p, _ in files[:K]]
        sym = [
            (view.paths[f], view.items(f)[i][3])
            for f, i, _ in symbols
            if view.items(f)[i][0] not in {"impl", "mod"}
        ][:K]
        pack_files = {u["path"] for u in chosen}
        grep_top = case["grep"][:K]
        grep_read = sum(sizes(root, [view.shas[p] for p in grep_top if p in view.shas])) / 3.7
        truth_read = sum(sizes(root, [view.shas[p] for p in truth])) / 3.7
        rows.append(
            {
                "commit": case["commit"][:10],
                "truth": len(truth),
                "added": case["added"],
                "ctx_r10": recall(top, truth),
                "ctx_hit": bool(set(top) & truth),
                "ctx_sym_r10": recall(sym, case["symbols"]),
                "ctx_tokens": tokens_of(text),
                "pack_tokens": tokens_of(packed),
                "pack_r": recall(pack_files, truth),
                "grep_r10": recall(grep_top, truth),
                "grep_hit": bool(set(grep_top) & truth),
                "grep_tokens": case["grep_tokens"],
                "grep_read_tokens": round(grep_read),
                "truth_read_tokens": round(truth_read),
            }
        )

    return rows


def summary(rows):
    def mean(key):
        values = [r[key] for r in rows if r[key] is not None]
        return statistics.mean(values) if values else 0.0

    def median(key):
        return statistics.median(r[key] for r in rows) if rows else 0

    scored = [r for r in rows if r["truth"]]

    return {
        "cases": len(rows),
        "with_truth": len(scored),
        "recall@10 files ctx": round(mean("ctx_r10"), 3),
        "recall@10 files grep": round(mean("grep_r10"), 3),
        "hit@10 ctx": round(sum(r["ctx_hit"] for r in scored) / max(1, len(scored)), 3),
        "hit@10 grep": round(sum(r["grep_hit"] for r in scored) / max(1, len(scored)), 3),
        "recall@10 symbols ctx": round(mean("ctx_sym_r10"), 3),
        "pack file recall": round(mean("pack_r"), 3),
        "tokens find mean/median": (round(mean("ctx_tokens")), median("ctx_tokens")),
        "tokens pack mean/median": (round(mean("pack_tokens")), median("pack_tokens")),
        "tokens grep -n mean/median": (round(mean("grep_tokens")), median("grep_tokens")),
        "tokens grep top10 whole-file reads mean/median": (
            round(mean("grep_read_tokens")),
            median("grep_read_tokens"),
        ),
        "tokens truth whole-file reads mean/median": (
            round(mean("truth_read_tokens")),
            median("truth_read_tokens"),
        ),
    }


def main(root, args):
    started = time.perf_counter()
    cases = build_cases(root, args.ref, args.commits, args.code)
    built = time.perf_counter() - started
    tune_set, held = cases[: args.tune], cases[args.tune :]
    params, best = (
        tune(tune_set) if args.grid else (dict(DEFAULTS), objective(score(tune_set, DEFAULTS)))
    )
    result = {
        "ref": git(root, "rev-parse", args.ref).strip(),
        "params": params,
        "tune_objective": round(best, 4),
        "build_seconds": round(built, 1),
    }

    for name, subset in (("tune", tune_set), ("held_out", held)):
        rows = report(root, subset, params, 2000)
        result[name] = summary(rows)
        result[name + "_rows"] = rows

    result["held_out ablation recall@10 files"] = ablation(held, params)
    (root / ".target/ctx").mkdir(parents=True, exist_ok=True)
    (root / ".target/ctx/bench.json").write_text(json.dumps(result, indent=1, default=list))
    print(
        f"ref {result['ref'][:10]}  cases {len(cases)} (tune {len(tune_set)}, "
        f"held-out {len(held)})  build {built:.0f}s"
    )
    print("params " + " ".join(f"{k}={v}" for k, v in params.items()))

    for name in ("tune", "held_out"):
        print(f"[{name}] " + "; ".join(f"{k} {v}" for k, v in result[name].items()))

    print(
        "[held_out ablation recall@10 files] "
        + json.dumps(result["held_out ablation recall@10 files"])
    )

    return 0
