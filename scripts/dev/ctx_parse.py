"""Per-blob facts for the ctx index: items (symbols with spans), weighted terms, identifiers.

`facts(path, text)` is a pure function of the path and the blob content, so its result is
cached by blob SHA (ctx_index.py). Facts are plain tuples/dicts (marshal-safe):

    {"n": lines, "items": [Item tuple], "terms": {term: weight}, "ids": [identifier],
     "pkg": [name, [deps]] (Cargo.toml only)}

Term weights are fielded (BM25F style): path sub-words, defined symbol names, docs, headings
and body words (identifiers, comments, strings) get different weights.
"""

import ast
import re
import tomllib

from ctx_rust import Item, items as rust_items, lex
from ctx_terms import add, split

W_PATH, W_SYMBOL, W_DOC, W_BODY = 4.0, 2.0, 1.0, 0.3
VERSION = 4  # bump when facts change shape or content
IDENT = re.compile(r"[A-Za-z_][A-Za-z0-9_]{2,}")
HEADING = re.compile(r"^(#{1,6})\s+(.*?)\s*#*\s*$")
SOURCE_SUFFIXES = {".rs", ".py", ".md", ".toml", ".nix", ".sh", ".frag", ".vert", ".wgsl", ".comp"}


def indexable(path):
    """Whether PATH (repo-relative) is source or docs worth indexing."""
    name = path.rsplit("/", 1)[-1]

    if name in {"Cargo.lock", "flake.lock"}:
        return False

    suffix = name[name.rfind(".") :] if "." in name else ""

    if suffix in SOURCE_SUFFIXES or name == ".justfile":
        return True

    return suffix == "" and path.startswith("scripts/")


def rust_facts(text, terms):
    tokens = lex(text)
    found = rust_items(text, tokens)
    ids = set()

    for kind, value, _, _ in tokens:
        if kind == "id":
            ids.add(value)
            add(terms, split(value), W_BODY)
        elif kind in ("doc", "cmt", "str"):
            add(terms, split(value), W_DOC if kind == "doc" else W_BODY)

    return found, ids


def python_header(lines, node):
    start = node.lineno
    end = node.body[0].lineno - 1 if node.body else start
    header = " ".join(line.strip() for line in lines[start - 1 : max(start, end)])

    return header.split("):")[0] + ")" if "):" in header else header.rstrip(":")


def python_facts(text, terms):
    tree = ast.parse(text)
    lines = text.splitlines()
    found, ids = [], set()
    module_doc = ast.get_docstring(tree) or ""
    add(terms, split(module_doc), W_DOC)

    def visit(body, parent):
        for node in body:
            if not isinstance(node, (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)):
                continue

            kind = "class" if isinstance(node, ast.ClassDef) else "def"
            doc = ast.get_docstring(node) or ""
            add(terms, split(doc), W_DOC)
            start = min([node.lineno] + [d.lineno for d in node.decorator_list])
            header = python_header(lines, node)[:200]
            test = node.name.startswith("test")
            found.append(
                Item(
                    kind,
                    node.name,
                    parent,
                    node.lineno,
                    start,
                    node.end_lineno,
                    header,
                    doc.split("\n")[0],
                    test,
                )
            )

            if kind == "class":
                visit(node.body, node.name)

    visit(tree.body, "")

    for node in ast.walk(tree):
        if isinstance(node, (ast.Import, ast.ImportFrom)):
            names = [alias.name for alias in node.names] + [getattr(node, "module", None) or ""]
            ids.update(part for name in names for part in name.split(".") if part)
            continue

        name = node.id if isinstance(node, ast.Name) else getattr(node, "attr", None)

        if isinstance(name, str):
            ids.add(name)
            add(terms, split(name), W_BODY)
        elif isinstance(node, ast.Constant) and isinstance(node.value, str):
            add(terms, split(node.value), W_BODY)

    for match in re.finditer(r"#[^\n]*", text):
        add(terms, split(match.group()), W_BODY)

    return found, ids


def markdown_facts(text, terms):
    found, open_at = [], []
    lines = text.splitlines()

    for number, line in enumerate(lines, 1):
        match = HEADING.match(line)

        if not match:
            add(terms, split(line), W_BODY)
            continue

        level, title = len(match.group(1)), match.group(2)
        add(terms, split(title), W_DOC * 2)

        while open_at and open_at[-1][0] >= level:
            close(found, open_at.pop()[1], number - 1)

        found.append(
            Item(
                "h" + str(level),
                title,
                open_at[-1][2] if open_at else "",
                number,
                number,
                len(lines),
                line.strip()[:200],
                "",
                False,
            )
        )
        open_at.append((level, len(found) - 1, title))

    return found, set()


def close(found, slot, end):
    found[slot] = found[slot]._replace(end=max(found[slot].line, end))


def text_facts(text, terms):
    add(terms, split(text), W_BODY)
    found = []

    for number, line in enumerate(text.splitlines(), 1):
        match = re.match(r"^(?:function\s+)?([A-Za-z_][\w-]*)\s*\(\)\s*\{", line)

        if match:
            found.append(
                Item(
                    "sh", match.group(1), "", number, number, number, line.strip()[:200], "", False
                )
            )

    return found, set(IDENT.findall(text)) if len(text) < 200_000 else set()


def cargo_package(text):
    try:
        data = tomllib.loads(text)
    except tomllib.TOMLDecodeError:
        return None

    if "package" not in data or "name" not in data["package"]:
        return None

    deps = sorted(
        {
            name
            for table in ("dependencies", "build-dependencies", "dev-dependencies")
            for name in data.get(table, {})
        }
    )

    return [data["package"]["name"], deps]


def facts(path, text):
    terms = {}
    add(terms, split(path), W_PATH)
    suffix = path[path.rfind(".") :] if "." in path.rsplit("/", 1)[-1] else ""
    parser = {".rs": rust_facts, ".py": python_facts, ".md": markdown_facts}.get(suffix, text_facts)

    try:
        found, ids = parser(text, terms)
    except (SyntaxError, ValueError, RecursionError):
        found, ids = text_facts(text, terms)

    for item in found:
        add(terms, split(item.name), W_SYMBOL)

    result = {
        "n": text.count("\n") + (0 if text.endswith("\n") or not text else 1),
        "items": [tuple(item) for item in found],
        "terms": {term: round(weight, 2) for term, weight in terms.items()},
        "ids": sorted(ids),
    }

    if path.endswith("Cargo.toml"):
        result["pkg"] = cargo_package(text)

    return result
