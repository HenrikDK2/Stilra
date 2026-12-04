"""Blank-line rules inside function bodies, so logical steps stand apart.

Every rule yields the 1-based line number before which a blank line belongs.
"""

import ast
import re

# Statement keywords that open a block when they start a line.
BLOCK_START = re.compile(
    r"(?:for|while|loop|if|match|unsafe)\b(?!!)|let\b.*=\s*(?:match|if|loop)\b"
)

# Openers whose closing brace ends a statement (not a match arm or call argument).
STATEMENT_OPENER = re.compile(r"(?:for|while|loop|if|match|unsafe|let|else)\b|\}\s*else\b|\{$")

FUNCTION_OPENER = re.compile(r"\bfn\b.*\{$")

# Line starts that continue the previous expression instead of beginning a statement.
CONTINUATION = ("}", ")", "]", ".", "?", ";", ",", "=>", "else", "&&", "||", "as ")

COMPOUND = (
    ast.If,
    ast.For,
    ast.AsyncFor,
    ast.While,
    ast.With,
    ast.AsyncWith,
    ast.Try,
    ast.Match,
)

NESTED_SCOPE = (ast.FunctionDef, ast.AsyncFunctionDef, ast.ClassDef)


def indent_of(line):
    return len(line) - len(line.lstrip())


def is_attached(text_line):
    """Comments and attributes belong to the statement below them."""
    content = text_line.strip()
    return content.startswith(("//", "#"))


def gap_above(lines, index, attached):
    """Return the insertion line above `index`, or None when a blank line already separates it."""
    above = index - 1

    while above >= 0 and attached(lines[above]):
        above -= 1

    if above < 0 or not lines[above].strip():
        return None

    return above + 2


def rust_spacing(source, masked):
    """Yield insertion lines for Rust bodies: around blocks and before a function's tail."""
    code = masked.splitlines()
    text = source.splitlines()
    openers = brace_openers(code)

    for index, line in enumerate(code):
        content = line.strip()

        if not content:
            continue

        gap = gap_above(text, index, is_attached)

        if gap is None:
            continue

        previous = code[gap - 2]
        previous_content = previous.strip()

        if indent_of(previous) != indent_of(line):
            continue

        if starts_block(content) and previous_content.endswith((";", "}")):
            yield gap
            continue

        closes_block = closes_statement(previous_content, openers.get(gap - 2))

        if closes_block and not content.startswith(CONTINUATION):
            yield gap

    yield from rust_tails(code, text, openers)


def starts_block(content):
    if content.startswith("let"):
        return bool(BLOCK_START.match(content)) and content.endswith("{")

    return bool(BLOCK_START.match(content))


def closes_statement(previous_content, opener):
    if previous_content == "}":
        return opener is None or is_statement_opener(opener)

    if previous_content == "};":
        return opener is not None and opener.startswith("let")

    return False


def is_statement_opener(opener):
    return bool(STATEMENT_OPENER.match(opener)) and "=>" not in opener


def brace_openers(code):
    """Map each closing-brace line to the trimmed text of the line that opened that brace."""
    stack = []
    openers = {}

    for index, line in enumerate(code):
        for char in line:
            if char == "{":
                stack.append(index)
            elif char == "}" and stack:
                openers[index] = code[stack.pop()].strip()

    return openers


def rust_tails(code, text, openers):
    """A function's tail expression or final return stands apart from the statements above it."""
    for closing, opener in openers.items():
        if code[closing].strip() != "}" or not FUNCTION_OPENER.search(opener):
            continue

        body_indent = indent_of(code[closing]) + 4
        tail = closing - 1

        while tail >= 0 and not is_statement_start(code[tail], body_indent):
            tail -= 1

        if tail < 0:
            continue

        tail_content = code[tail].strip()
        last_content = code[closing - 1].strip()
        has_tail = tail_content.startswith("return") or not last_content.endswith(";")
        statements_above = count_statements_above(code, tail, body_indent)

        if not has_tail or statements_above < 2:
            continue

        gap = gap_above(text, tail, is_attached)
        previous_content = code[gap - 2].strip() if gap else ""

        if gap and previous_content.endswith(";"):
            yield gap


def is_statement_start(line, body_indent):
    content = line.strip()
    return bool(content) and indent_of(line) == body_indent and not content.startswith(CONTINUATION)


def count_statements_above(code, tail, body_indent):
    """Count statement starts in the body above the tail, stopping at the function opener."""
    count = 0
    index = tail - 1

    while index >= 0 and (not code[index].strip() or indent_of(code[index]) >= body_indent):
        if is_statement_start(code[index], body_indent):
            count += 1

        index -= 1

    return count


def python_spacing(source):
    """Yield insertion lines for Python function bodies, mirroring the Rust rules."""
    lines = source.splitlines()

    def attached(line):
        return line.strip().startswith("#")

    for function in ast.walk(ast.parse(source)):
        if not isinstance(function, (ast.FunctionDef, ast.AsyncFunctionDef)):
            continue

        for body in statement_lists(function):
            yield from python_body_gaps(body, lines, attached, final=body is function.body)


def statement_lists(function):
    """Yield every statement list inside one function, excluding nested functions and classes."""
    pending = [function]

    while pending:
        node = pending.pop()

        for field in ("body", "orelse", "finalbody", "handlers", "cases"):
            statements = getattr(node, field, None)

            if not isinstance(statements, list) or not statements:
                continue

            if isinstance(statements[0], ast.stmt):
                yield statements

            for child in statements:
                if not isinstance(child, NESTED_SCOPE):
                    pending.append(child)


def is_docstring(statement):
    return isinstance(statement, ast.Expr) and isinstance(statement.value, ast.Constant)


def python_body_gaps(body, lines, attached, final):
    if is_docstring(body[0]):
        body = body[1:]

    for index in range(1, len(body)):
        statement = body[index]
        previous = body[index - 1]

        if isinstance(statement, NESTED_SCOPE) or isinstance(previous, NESTED_SCOPE):
            continue

        is_compound = isinstance(statement, COMPOUND)
        after_compound = isinstance(previous, COMPOUND)
        is_final_return = (
            final and index == len(body) - 1 and isinstance(statement, ast.Return) and index >= 2
        )

        if is_compound or after_compound or is_final_return:
            gap = gap_above(lines, statement.lineno - 1, attached)

            if gap is not None:
                yield gap
