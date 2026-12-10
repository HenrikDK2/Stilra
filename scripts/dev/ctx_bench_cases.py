"""Benchmark cases for ctx: one per commit, indexed exactly as the tree stood before it.

For each evaluated commit C with parent P the case holds:
- a `MiniView` of P's tree (facts from the blob cache, so only changed blobs are parsed), with
  postings for the query terms only; file text is read from P's blobs, not the worktree;
- a `FrozenHistory` of co-change counts over commits strictly before C (no leakage);
- the truth: indexable files C modified or deleted (added files cannot be retrieved and are
  counted separately) and the items whose old spans overlap C's diff hunks;
- the `git grep -n -i -F` baseline over P for the same query words.
"""

from array import array
import re
import subprocess

from ctx_cmds import enclosing
from ctx_index import BlobCache, blob_facts, git, tree_files
from ctx_parse import indexable
from ctx_store import symbol_terms
from ctx_terms import query_terms, stem

HUNK = re.compile(r"^@@ -(\d+)(?:,(\d+))? ")


class MiniView:
    def __init__(self, root, facts, shas, terms, memo):
        self.root = root
        self.paths = sorted(facts)
        self.fid = {p: n for n, p in enumerate(self.paths)}
        self.facts, self.shas = facts, shas
        self.lens = array("f", (memo_len(memo, facts[p]) for p in self.paths))
        self.avg = sum(self.lens) / max(1, len(self.lens))
        self.crates = crate_graph_cached(memo, facts)
        self.data = {"slen": memo.setdefault("slen", 8.0)}
        self.post = {
            t: [
                (n, facts[p]["terms"][t])
                for n, p in enumerate(self.paths)
                if t in facts[p]["terms"]
            ]
            for t in terms
        }
        self.spost = {}

        for t in terms:
            rows = []

            for n, p in enumerate(self.paths):
                for index, weight in memo_symbols(memo, facts[p]).get(t, ()):
                    rows.append((n, index, weight))

            self.spost[t] = rows

        self._text = {}

    def postings(self, term):
        return self.post.get(term, [])

    def spostings(self, term):
        return self.spost.get(term, [])

    def items(self, fid):
        return self.facts[self.paths[fid]]["items"]

    def lines(self, fid):
        return self.facts[self.paths[fid]]["n"]

    def crate_of(self, path):
        best = None

        for name, (directory, _) in self.crates.items():
            if (directory == "" or path.startswith(directory + "/")) and (
                best is None or len(directory) > len(self.crates[best][0])
            ):
                best = name

        return best

    def text_of(self, path):
        if path not in self._text:
            out = subprocess.run(
                ["git", "cat-file", "blob", self.shas[path]],
                cwd=self.root,
                capture_output=True,
                check=False,
            )
            self._text[path] = out.stdout.decode("utf-8", "replace")

        return self._text[path]


def memo_len(memo, fact):
    lens = memo.setdefault("len", {})
    key = id(fact)

    if key not in lens:
        lens[key] = (sum(fact["terms"].values()), fact)

    return lens[key][0]


def memo_symbols(memo, fact):
    table = memo.setdefault("sym", {})
    key = id(fact)

    if key not in table:
        inverted = {}

        for index, item in enumerate(fact["items"]):
            for term, weight in symbol_terms(item).items():
                inverted.setdefault(term, []).append((index, weight))

        table[key] = (inverted, fact)

    return table[key][0]


def crate_graph_cached(memo, facts):
    from ctx_store import crate_graph

    key = tuple(sorted((p, id(f)) for p, f in facts.items() if p.endswith("Cargo.toml")))

    if memo.get("crates_key") != key:
        memo["crates_key"], memo["crates"] = key, crate_graph(facts)

    return memo["crates"]


class FrozenHistory:
    def __init__(self, live, paths):
        self.rows = {p: live.neighbours(p) for p in paths}
        self.counts = live.recent()

    def neighbours(self, path, limit=40):
        return self.rows.get(path, [])[:limit]

    def recent(self):
        return self.counts


def diff_raw(root, old, new):
    """[(status, path, new sha)] between two commits (no renames)."""
    out = git(root, "diff-tree", "-r", "--no-renames", "--raw", "-z", old, new)
    parts, rows = out.split("\0"), []

    for at in range(0, len(parts) - 1, 2):
        meta, path = parts[at], parts[at + 1]

        if meta.startswith(":"):
            fields = meta[1:].split()
            rows.append((fields[4], path, fields[3], fields[1]))

    return rows


def symbol_truth(root, parent, commit, facts, paths):
    out = (
        git(root, "diff", "-U0", "--no-renames", parent, commit, "--", *sorted(paths))
        if paths
        else ""
    )
    truth, path = set(), None

    for line in out.splitlines():
        if line.startswith("--- "):
            path = line[6:] if line.startswith("--- a/") else None

        match = HUNK.match(line)

        if match and path in facts:
            start, count = int(match.group(1)), int(match.group(2) or "1")

            for number in range(max(1, start), start + max(1, count)):
                item = enclosing(
                    [
                        i
                        for i in facts[path]["items"]
                        if i[0] not in {"mod", "impl", "trait", "class"}
                    ],
                    number,
                )

                if item:
                    truth.add((path, item[3]))

    return truth


def grep_baseline(root, parent, terms):
    """(ranked paths, output tokens) of `git grep -n -i -F -e T...` over PARENT."""
    if not terms:
        return [], 0

    args = (
        ["git", "grep", "-n", "-I", "-i", "-F"] + [x for t in terms for x in ("-e", t)] + [parent]
    )
    out = subprocess.run(args, cwd=root, capture_output=True, check=False).stdout.decode(
        "utf-8", "replace"
    )
    per_file, size = {}, 0

    for line in out.splitlines():
        rest = line[len(parent) + 1 :]
        size += len(rest.encode()) + 1
        path, _, text = rest.partition(":")
        low = text.lower()
        seen = per_file.setdefault(path, [set(), 0])
        seen[0].update(t for t in terms if t in low)
        seen[1] += 1

    ranked = sorted(per_file, key=lambda p: (-len(per_file[p][0]), -per_file[p][1], p))

    return ranked, round(size / 3.7)


class CaseBuilder:
    """Walks evaluated commits oldest first, keeping P's facts up to date incrementally."""

    def __init__(self, root):
        self.root = root
        self.blobs = BlobCache(root / ".target/ctx/blobs")
        self.shas, self.facts, self.parent, self.memo = {}, {}, None, {}

    def move_to(self, parent):
        if self.parent is None:
            self.shas = tree_files(self.root, parent)
            self.facts = blob_facts(self.root, self.shas, self.blobs)
            sizes = [
                sum(symbol_terms(item).values())
                for fact in self.facts.values()
                for item in fact["items"]
            ]
            self.memo["slen"] = sum(sizes) / max(1, len(sizes))
        else:
            changed = {}

            for status, path, sha, mode in diff_raw(self.root, self.parent, parent):
                if status == "D" or not indexable(path) or mode == "120000":
                    self.shas.pop(path, None)
                    self.facts.pop(path, None)
                else:
                    changed[path] = self.shas[path] = sha

            self.facts.update(blob_facts(self.root, changed, self.blobs))

        self.parent = parent

    def build(self, commit, parent, subject, live, rank_fn):
        self.move_to(parent)
        terms = query_terms(subject)
        view = MiniView(self.root, dict(self.facts), dict(self.shas), terms, self.memo)
        rows = diff_raw(self.root, parent, commit)
        truth = {p for s, p, _, _ in rows if s in "MD" and p in self.facts}
        added = sum(1 for s, p, _, _ in rows if s == "A" and indexable(p))
        files, _ = rank_fn(view, subject, None)
        history = FrozenHistory(live, [p for p, _ in files[:80]])
        grep_words = list(
            dict.fromkeys(
                w for w in re.findall(r"[a-z0-9_]{3,}", subject.lower()) if stem(w) in terms
            )
        )
        grep_ranked, grep_tokens = grep_baseline(self.root, parent, grep_words or terms)

        return {
            "commit": commit,
            "subject": subject,
            "view": view,
            "history": history,
            "truth": truth,
            "added": added,
            "symbols": symbol_truth(self.root, parent, commit, self.facts, truth),
            "grep": grep_ranked[:50],
            "grep_tokens": grep_tokens,
        }
