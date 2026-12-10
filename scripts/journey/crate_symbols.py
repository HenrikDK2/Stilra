"""Name-level reach of a changed Rust file, for journey selection.

`reach(scanned, changed)` takes the files of ONE package and returns the names the change can
surface: the names the changed file declares (fn, struct, enum, trait, type, const, static,
macro, `as` aliases), widened inside the package by one round (a file that mentions an
affected name makes its own declared names affected too). `mentions(scanned, names)` lists the
files of other packages that mention any of them. Names match as words, so a collision only
widens the selection; ubiquitous short names (`new`, `from`, ...) and plain lowercase words
shorter than nine characters never count as names, and a plain lowercase word counts as a
mention only as a path segment or inside a `use`. The per-file scan is cached under
`$CARGO_TARGET_DIR/flow/` keyed by mtime and size.
"""

import os
import pickle
import re
from pathlib import Path

DECLARED = re.compile(
    r"\b(?:fn|struct|enum|trait|type|const|static|union|macro_rules!)\s+([A-Za-z_]\w*)"
)
DECLARATION = re.compile(
    r"\b(fn|struct|enum|trait|type|const|static|mod|union|macro_rules!)\s+[A-Za-z_]\w*"
)
IMPLS = re.compile(r"\bimpl(?:<[^>]*>)?\s+(?:[\w:<>]+\s+for\s+)?([A-Za-z_]\w*)")
ITEM_START = re.compile(
    r"(?m)^(?=(?:pub(?:\([^)]*\))?\s+)?(?:async\s+|unsafe\s+|const\s+)*"
    r"(?:fn|struct|enum|impl|trait|type|static|const|union|mod|macro_rules!)\b)"
)
ALIASED = re.compile(r"\bas\s+([A-Za-z_]\w*)")
PUB_USE = re.compile(r"\bpub(?:\([^)]*\))?\s+use\s[^;]*;", re.S)
USE = re.compile(r"\buse\s[^;]*;", re.S)
WORD = re.compile(r"[A-Za-z_]\w*")
SEGMENT = re.compile(r"::\s*([a-z]\w*)")
MIN_LENGTH = 4
PLAIN_LENGTH = 9
HOPS = 3
COMMON = frozenset(
    "new from default main test tests with into self Self mod fmt drop clone next read write "
    "open close init run start stop send recv name data size len get set push pop take free "
    "none some true false from_str to_string as_str as_ref as_mut deref build call apply".split()
)


def cache_path(root):
    target = Path(os.environ.get("CARGO_TARGET_DIR") or root / ".target")

    return target / "flow/journey-symbols-10.pickle"


def plain(name):
    return name.islower() and "_" not in name


def keep(names):
    """Names worth following: not ubiquitous, and a plain lowercase word only when long."""
    return {
        n
        for n in names
        if len(n) >= MIN_LENGTH and n not in COMMON and not (plain(n) and len(n) < PLAIN_LENGTH)
    }


def names_of(text):
    """(declared, mentioned) name sets of one piece of source."""
    declared = set(DECLARED.findall(text)) | set(ALIASED.findall(text)) | set(IMPLS.findall(text))
    # Declarations are not mentions; a plain lowercase word is a variable as often as a
    # function, so it only counts as a path segment or inside a `use`.
    body = DECLARATION.sub(r"\1 ", text)
    mentions = {n for n in WORD.findall(body) if not plain(n)}
    mentions.update(SEGMENT.findall(body))

    for statement in USE.findall(body):
        mentions.update(WORD.findall(statement))

    return frozenset(keep(declared)), frozenset(keep(mentions))


def scan_file(text):
    """(declared, mentions, aliases, items): file-wide names, `X as Y` pairs, per-item names.

    An item starts at a top-level keyword line, so a file that declares many things is not hit
    wholesale by a mention inside one of them (rustfmt keeps items at column 0).
    """
    aliases = []

    for statement in PUB_USE.findall(text):
        for item in re.split(r"[,{}]", statement):
            if ALIASED.search(item):
                aliases.append(frozenset(keep(set(WORD.findall(item)) - {"pub", "use", "as"})))

    declared, mentions = names_of(text)
    items = tuple(names_of(chunk) for chunk in ITEM_START.split(text))

    return declared, mentions, tuple(aliases), items


def scan(root, files):
    """{file: (declared, mentions, aliases, items)} for repo-relative `files`, cached."""
    path = cache_path(root)

    try:
        cache = pickle.loads(path.read_bytes())
    except (OSError, pickle.UnpicklingError, EOFError, AttributeError):
        cache = {}

    found = {}
    dirty = False

    for file in files:
        stat = (root / file).stat()
        stamp = (stat.st_mtime_ns, stat.st_size)
        old = cache.get(file)

        if old and old[0] == stamp:
            found[file] = old[1]
            continue

        found[file] = scan_file((root / file).read_text(errors="replace"))
        cache[file] = (stamp, found[file])
        dirty = True

    if dirty:
        try:
            path.parent.mkdir(parents=True, exist_ok=True)
            temporary = path.with_suffix(f".{os.getpid()}")
            temporary.write_bytes(pickle.dumps(cache))
            temporary.replace(path)
        except OSError:
            pass

    return found


def reach(scanned, changed):
    """Names the `changed` files surface, widened by `HOPS` rounds inside `scanned` (one package).

    Each round adds the declared names of the items (not the files) that mention an affected
    name. The foundation types of a crate (Rgba in the colour crate) reach every item after a
    few rounds, so the depth is bounded; deeper indirection inside one crate is the known blind
    spot and is only caught when a consumer mentions a name the bounded walk reached.
    """
    names = set()

    for file in changed:
        names |= scanned[file][0]

    for _ in range(HOPS):
        for _, _, aliases, _ in scanned.values():
            for pair in aliases:
                if not pair.isdisjoint(names):
                    names |= pair

        names |= {
            name
            for _, _, _, items in scanned.values()
            for declared, mentioned in items
            if not mentioned.isdisjoint(names)
            for name in declared
        }

    return names


def mentions(scanned, names):
    """Files of `scanned` that mention any of `names`."""
    return {file for file, (_, found, _, _) in scanned.items() if not found.isdisjoint(names)}
