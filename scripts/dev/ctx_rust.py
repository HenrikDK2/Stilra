"""Rust item extraction for the ctx index: a lexer plus a brace-scoped item walker.

Not a full parser: it lexes comments, (raw/byte) strings, chars and lifetimes exactly, then
tracks `{}`/`()`/`[]` nesting. Items are recognised only directly inside a file, `mod`, `impl`,
`trait` or `extern` block, so code inside function bodies never yields symbols. Each item is
`Item(kind, name, parent, line, start, end, sig, doc, test)`; `start` includes its docs and
attributes, `end` is the line of its closing `}` or `;`.
"""

from collections import namedtuple
import re

Item = namedtuple("Item", "kind name parent line start end sig doc test")
TOKEN = re.compile(
    r"(?P<doc>///[^\n]*|//![^\n]*)|(?P<cmt>//[^\n]*|/\*[\s\S]*?\*/)"
    r'|(?P<str>[bc]?r(?P<h>#*)"[\s\S]*?"(?P=h)|[bc]?"(?:\\[\s\S]|[^"\\])*")'
    r"|(?P<chr>b?'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F]+\}|.)|[^\\'\n])')"
    r"|(?P<life>'[A-Za-z_]\w*)|(?P<id>(?:r#)?[A-Za-z_]\w*)|(?P<num>[0-9][\w.]*)"
    r"|(?P<p>::|->|=>|\S)"
)
ITEM_KINDS = {"fn", "struct", "enum", "trait", "impl", "mod", "const", "static", "type", "union"}
CONTAINERS = {"file", "mod", "impl", "trait", "extern"}
MODIFIERS = {"pub", "unsafe", "async", "const", "extern", "default", "crate", "super", "in"}


def lex(text):
    """[(kind, value, offset, line)] with comments kept (doc vs plain)."""
    tokens, line, last = [], 1, 0

    for match in TOKEN.finditer(text):
        start = match.start()
        line += text.count("\n", last, start)
        last = start
        tokens.append(
            (match.lastgroup if match.lastgroup != "h" else "str", match.group(), start, line)
        )

    return tokens


def impl_name(header):
    """Self type of an impl header token list (after `impl`)."""
    angle, words, after_for = 0, [], None

    for kind, value, _, _ in header:
        if value == "<":
            angle += 1
        elif value == ">":
            angle -= 1
        elif angle == 0 and kind == "id":
            if value == "for":
                after_for = len(words)
            elif value == "where":
                break
            elif value not in {"dyn", "mut", "const", "unsafe"}:
                words.append(value)

    if after_for is not None and after_for < len(words):
        return words[after_for:][-1] if words[after_for:] else words[-1]

    return words[-1] if words else "?"


class Walker:
    def __init__(self, text):
        self.text = text
        self.items = []
        self.scopes = [("file", None, False)]  # (kind, item index or None, test)
        self.reset()

    def reset(self):
        self.lead = None  # offset of the first modifier of the next item
        self.lead_line = None  # first doc/attribute line of the next item
        self.doc = None
        self.test = False

    def run(self, tokens):
        index, count = 0, len(tokens)

        while index < count:
            index = self.step(tokens, index)

        return self.items

    def container(self):
        return self.scopes[-1][0] in CONTAINERS

    def step(self, tokens, index):
        kind, value, offset, line = tokens[index]

        if value == "{":
            back = [tokens[at][1] for at in range(max(0, index - 2), index)]
            foreign = self.container() and "extern" in back
            self.scopes.append(("extern" if foreign else "block", None, self.scopes[-1][2]))
            self.reset()
            return index + 1

        if value == "}":
            if len(self.scopes) > 1:
                self.close(self.scopes.pop(), line)

            self.reset()
            return index + 1

        if not self.container():
            return index + 1

        if kind == "doc":
            if value.startswith("//!"):
                return index + 1

            self.mark(line)

            if value.startswith("///") and self.doc is None:
                self.doc = value[3:].strip()

            return index + 1

        if value == "#":
            return self.attribute(tokens, index, line)

        if value == ";":
            self.reset()
            return index + 1

        if kind == "id" and (value in ITEM_KINDS or value == "macro_rules"):
            return self.item(tokens, index)

        if kind == "id" and value in MODIFIERS or value == "(" and self.lead is not None:
            if self.lead is None:
                self.lead = offset
                self.mark(line)

            return self.skip_group(tokens, index) if value == "(" else index + 1

        return index + 1

    def mark(self, line):
        if self.lead_line is None:
            self.lead_line = line

    def attribute(self, tokens, index, line):
        self.mark(line)
        end = self.skip_group(tokens, index + 1 + (tokens[index + 1][1] == "!"))
        words = {value for kind, value, _, _ in tokens[index:end] if kind == "id"}

        if "test" in words and ("cfg" in words or len(words) <= 2):
            self.test = True

        return end

    def skip_group(self, tokens, index):
        """Index after the bracket group starting at INDEX (no-op if not an opener)."""
        pairs = {"(": ")", "[": "]"}

        if index >= len(tokens) or tokens[index][1] not in pairs:
            return index

        depth = 0

        for at in range(index, len(tokens)):
            value = tokens[at][1]

            if value in pairs:
                depth += 1
            elif value in (")", "]"):
                depth -= 1

                if depth == 0:
                    return at + 1

        return len(tokens)

    def item(self, tokens, index):
        kind, line = tokens[index][1], tokens[index][3]

        if (
            kind == "const"
            and index + 1 < len(tokens)
            and tokens[index + 1][1] in {"fn", "unsafe", "async", "extern"}
        ):
            self.lead = self.lead if self.lead is not None else tokens[index][2]
            self.mark(line)
            return index + 1

        start_offset = self.lead if self.lead is not None else tokens[index][2]
        at, nest = index + 1, 0
        # A const/static initializer may hold braces; only its `;` ends the item.
        opens, closes = ("([{", ")]}") if kind in {"const", "static"} else ("([", ")]")

        if kind == "macro_rules" and at < len(tokens) and tokens[at][1] == "!":
            at += 1

        while at < len(tokens):
            value = tokens[at][1]

            if value in opens:
                nest += 1
            elif value in closes:
                nest -= 1
            elif nest == 0 and value in "{;":
                break

            at += 1

        header = tokens[index + 1 : at]

        if kind == "impl":
            name = impl_name(header)
        else:
            names = [v for k, v, _, _ in header if k == "id" and v not in {"fn", "unsafe", "async"}]
            name = names[0] if names else "?"

        end_offset = tokens[at][2] if at < len(tokens) else len(self.text)
        sig = " ".join(self.text[start_offset:end_offset].split())

        if kind in {"const", "static", "type"}:
            sig = sig.split(" = ", 1)[0]

        parent = self.parent_name()
        test = self.test or self.scopes[-1][2]
        record = Item(
            kind, name, parent, line, self.lead_line or line, line, sig[:200], self.doc or "", test
        )
        self.items.append(record)
        slot = len(self.items) - 1
        self.reset()

        if at >= len(tokens):
            return at

        if tokens[at][1] == ";":
            self.items[slot] = record._replace(end=tokens[at][3])
            return at + 1

        scope = kind if kind in CONTAINERS else "body"
        self.scopes.append((scope, slot, test))

        return at + 1

    def parent_name(self):
        for _, slot, _ in reversed(self.scopes):
            if slot is not None:
                item = self.items[slot]
                return item.name if item.kind in {"impl", "trait", "mod"} else ""

        return ""

    def close(self, scope, line):
        _, slot, _ = scope

        if slot is not None:
            self.items[slot] = self.items[slot]._replace(end=line)


def items(text, tokens=None):
    return Walker(text).run(tokens if tokens is not None else lex(text))
