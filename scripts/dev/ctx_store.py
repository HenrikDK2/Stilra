"""Query-time view of the ctx index: compact inverted postings derived from per-file facts.

`derive(facts)` turns {path: facts} into a marshal-friendly dict of packed arrays, so a warm
query loads a few hundred KB instead of every file's term table:

- `paths`: sorted file paths (file id = position); `lens`: field-weighted length per file.
- `post`: term -> (file ids `I`, weights `f`) as bytes.
- `spost`: term -> (symbol keys `I` = fid << 12 | item index, weights `f`) as bytes.
- `items`: per file, the marshalled item list (decoded on demand).
- `ids`: exact identifier -> file ids `I` (callers and references), `crates`: package graph.
"""

from array import array
import marshal

from ctx_terms import split

W_NAME, W_PARENT, W_SDOC = 3.0, 1.0, 1.0
ITEM_BITS = 12


def packed(pairs):
    keys, weights = array("I"), array("f")

    for key, weight in pairs:
        keys.append(key)
        weights.append(weight)

    return keys.tobytes(), weights.tobytes()


def unpack(entry):
    keys, weights = array("I"), array("f")
    keys.frombytes(entry[0])
    weights.frombytes(entry[1])

    return zip(keys, weights)


def symbol_terms(item):
    kind, name, parent, _, _, _, _, doc, _ = item
    terms = {}

    for words, weight in ((split(name), W_NAME), (split(parent), W_PARENT), (split(doc), W_SDOC)):
        for word in words:
            terms[word] = terms.get(word, 0.0) + weight

    return terms


def crate_graph(facts):
    found = {}

    for path, fact in facts.items():
        pkg = fact.get("pkg")

        if path.endswith("Cargo.toml") and pkg:
            found[pkg[0]] = (path.rsplit("/", 1)[0] if "/" in path else "", pkg[1])

    return {name: (d, [x for x in deps if x in found]) for name, (d, deps) in found.items()}


def derive(facts):
    paths = sorted(facts)
    post, spost, ids, lens, items, slens = {}, {}, {}, [], [], []

    for fid, path in enumerate(paths):
        fact = facts[path]
        lens.append(sum(fact["terms"].values()))

        for term, weight in fact["terms"].items():
            post.setdefault(term, []).append((fid, weight))

        for ident in fact["ids"]:
            ids.setdefault(ident, array("I")).append(fid)

        listed = fact["items"][: (1 << ITEM_BITS) - 1]
        items.append(marshal.dumps(listed))

        for index, item in enumerate(listed):
            terms = symbol_terms(item)
            slens.append(sum(terms.values()))

            for term, weight in terms.items():
                spost.setdefault(term, []).append((fid << ITEM_BITS | index, weight))

    return {
        "paths": paths,
        "lens": array("f", lens).tobytes(),
        "slen": sum(slens) / max(1, len(slens)),
        "post": {term: packed(pairs) for term, pairs in post.items()},
        "spost": {term: packed(pairs) for term, pairs in spost.items()},
        "items": items,
        "ids": {ident: fids.tobytes() for ident, fids in ids.items()},
        "crates": crate_graph(facts),
        "lines": [facts[p]["n"] for p in paths],
    }


class View:
    """Decoded accessors over a derived dict."""

    def __init__(self, data):
        self.data = data
        self.paths = data["paths"]
        self.fid = {path: n for n, path in enumerate(self.paths)}
        self.lens = array("f")
        self.lens.frombytes(data["lens"])
        self.avg = sum(self.lens) / max(1, len(self.lens))
        self.crates = data["crates"]
        self._items = {}

    def postings(self, term):
        entry = self.data["post"].get(term)
        return list(unpack(entry)) if entry else []

    def spostings(self, term):
        entry = self.data["spost"].get(term)
        return (
            [(key >> ITEM_BITS, key & ((1 << ITEM_BITS) - 1), w) for key, w in unpack(entry)]
            if entry
            else []
        )

    def items(self, fid):
        if fid not in self._items:
            self._items[fid] = marshal.loads(self.data["items"][fid])

        return self._items[fid]

    def referencing(self, ident):
        """File ids whose text names IDENT exactly."""
        entry = self.data["ids"].get(ident)
        fids = array("I")

        if entry:
            fids.frombytes(entry)

        return list(fids)

    def lines(self, fid):
        return self.data["lines"][fid]

    def text_of(self, path):
        try:
            return (self.root / path).read_text(encoding="utf-8", errors="replace")
        except OSError:
            return ""

    def crate_of(self, path):
        best = None

        for name, (directory, _) in self.crates.items():
            inside = directory == "" or path.startswith(directory + "/")

            if inside and (best is None or len(directory) > len(self.crates[best][0])):
                best = name

        return best

    def find_symbol(self, name):
        """[(fid, index)] of items named NAME (`Type::name` and `path:name` narrow it)."""
        path, _, rest = name.rpartition(":") if ":" in name and "::" not in name else ("", "", name)
        parent, _, leaf = rest.rpartition("::")
        found = []
        words = split(leaf)
        candidates = (
            {(fid, index) for fid, index, _ in self.spostings(words[0])} if words else set()
        )

        if not words:
            candidates = {
                (fid, i) for fid in range(len(self.paths)) for i in range(len(self.items(fid)))
            }

        for fid, index in sorted(candidates):
            item = self.items(fid)[index]

            if (
                item[1] == leaf
                and (not parent or item[2] == parent)
                and (not path or self.paths[fid].endswith(path))
            ):
                found.append((fid, index))

        return found
