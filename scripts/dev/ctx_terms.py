"""Term normalisation shared by the ctx index and its queries.

Identifiers split at `_`, `-`, `::`, case changes and digits; words are lowercased and lightly
stemmed (plural, -ing, -ed) the same way on both sides, so `WindowStates`, `window_state` and
"window states" meet on `window` + `state`.
"""

import re

WORD = re.compile(r"[A-Z]+(?=[A-Z][a-z])|[A-Z]?[a-z]+|[A-Z]+|[0-9]+")
STOP = frozenset(
    "a an and are as at be by for from in into is it its of on or the to with without via "
    "use uses used using make makes add adds added fix fixes fixed keep keeps only no not "
    "when then than this that these those so do does after before over under per new old "
    "all any each one two now more less also just still own out up off same instead".split()
)
# Short words that still carry meaning in this codebase.
SHORT = frozenset("gl ui ip io id fd os wm ab dl vm hz px".split())


def stem(word):
    if len(word) > 4 and word.endswith("ies"):
        return word[:-3] + "y"

    if len(word) > 5 and word.endswith("ing"):
        return word[:-3]

    if len(word) > 4 and word.endswith("ed") and not word.endswith("eed"):
        return word[:-2]

    if len(word) > 3 and word.endswith("s") and not word.endswith(("ss", "us", "is")):
        return word[:-1]

    return word


def split(text):
    """Every normalised sub-word of TEXT, in order, duplicates kept."""
    out = []

    for match in WORD.finditer(text):
        word = match.group().lower()

        if len(word) > 2 or word in SHORT:
            out.append(stem(word))

    return out


def query_terms(text):
    """Distinct query terms in order, stop words removed."""
    seen = []

    for word in split(text):
        if word not in STOP and word not in seen:
            seen.append(word)

    return seen


def add(counter, words, weight):
    for word in words:
        counter[word] = counter.get(word, 0.0) + weight


def tokens_of(text):
    """Estimated model tokens of TEXT (3.7 bytes per token, as token_model.py)."""
    return round(len(text.encode("utf-8", "replace")) / 3.7)
