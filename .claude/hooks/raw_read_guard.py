"""Detect raw code-reading shell commands (grep, cat, sed -n A,Bp ...) that have a cheaper tool."""

import os
import re
import shlex

RAW_MSG = (
    "Raw read command at the start of a segment: use the Grep tool (head_limit, glob), "
    "the Read tool (offset, limit) or the Glob tool. When a shell pipeline is truly "
    "needed, wrap it as `tools/scripts/dev/q CMD`."
)
HEREDOC = re.compile(r"<<-?\s*(['\"]?)(\w+)\1[^\n]*\n(.*?)(?:\n[ \t]*\2[ \t]*(?=\n|$)|\Z)", re.DOTALL)
PRINT_RANGE = re.compile(r"(?:\d+|\$)?(?:,(?:\d+|\$))?p")
LEAD = {"do", "then", "else", "{", "(", "!", "time", "nice", "env", "exec", "command", "sudo"}
ALWAYS = {"grep", "egrep", "fgrep", "rg", "find", "head", "tail"}


def segments(command):
    """Split on ; && || and newlines outside quotes; heredoc bodies are dropped."""
    command = HEREDOC.sub(lambda m: m.group(0)[: m.start(3) - m.start(0)], command)
    out, cur, quote, i = [], [], None, 0
    while i < len(command):
        c = command[i]
        if quote:
            if c == "\\" and quote == '"':
                cur.append(command[i : i + 2])
                i += 2
                continue
            if c == quote:
                quote = None
        elif c in "'\"":
            quote = c
        elif c == "\\":
            cur.append(command[i : i + 2])
            i += 2
            continue
        elif c in ";\n" or command[i : i + 2] in ("&&", "||"):
            out.append("".join(cur))
            cur = []
            i += 2 if c in "&|" else 1
            continue
        cur.append(c)
        i += 1
    out.append("".join(cur))
    return out


def command_words(segment):
    try:
        toks = shlex.split(segment, posix=True)
    except ValueError:
        toks = segment.split()
    while toks:
        t = toks[0]
        if re.match(r"^[A-Za-z_][A-Za-z0-9_]*=", t) or t in LEAD or t.endswith("tools/scripts/dev/dev"):
            toks = toks[1:]
        elif t[:1] in "({" and len(t) > 1:
            toks[0] = t[1:]
        else:
            break
    return toks


Q_LOG = re.compile(r"/tmp/q-[A-Za-z0-9]+\.log")


def q_log_read(args):
    """head/tail -n N (or -N) on q log files only."""
    files = []
    i = 0
    while i < len(args):
        a = args[i]
        if a == "-n" and i + 1 < len(args) and re.fullmatch(r"[+-]?\d+", args[i + 1]):
            i += 2
            continue
        if re.fullmatch(r"-n[+-]?\d+|-\d+", a):
            i += 1
            continue
        if a.startswith("-"):
            return False
        files.append(a)
        i += 1
    return bool(files) and all(Q_LOG.fullmatch(f) for f in files)


def raw_read(segment):
    """True when the segment itself starts a raw read command."""
    if "tools/scripts/dev/q" in segment:
        return False
    toks = command_words(segment)
    if not toks:
        return False
    cmd, args = os.path.basename(toks[0]), toks[1:]
    if cmd in ("head", "tail") and q_log_read(args):
        return False
    if cmd in ALWAYS:
        return True
    if cmd == "cat":
        return not re.search(r"<<|>", segment)
    if cmd == "ls":
        return any(a == "--recursive" or re.fullmatch(r"-[A-Za-z]*R[A-Za-z]*", a) for a in args)
    if cmd == "sed":
        flags = [a for a in args if a.startswith("-") and not a.startswith("--")]
        if any("i" in f for f in flags) or any(a.startswith("--in-place") for a in args):
            return False
        quiet = any("n" in f for f in flags) or "--quiet" in args or "--silent" in args
        scripts = [a for a in args if not a.startswith("-")]
        return quiet and any(PRINT_RANGE.fullmatch(s.replace(" ", "")) for s in scripts[:1])
    if cmd in ("awk", "gawk", "mawk"):
        return len([a for a in args if not a.startswith("-")]) >= 2
    return False


def raw_read_in(command):
    return any(raw_read(s) for s in segments(command))
