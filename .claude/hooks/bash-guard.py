"""Claude Code PreToolUse hook for Bash: heavy commands run in the background, no sleep polling.

Exit 2 with a stderr reason blocks the call; any other outcome allows it (fail open).
"""

import json
import os
import re
import shlex
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from raw_read_guard import RAW_MSG, raw_read_in  # noqa: E402

HEAVY_CRATES = {"wm", "stilra-wm", "stilra-bench"}
CARGO_HEAVY = {"build", "b", "test", "t", "nextest", "clippy", "check", "c", "bench"}
CARGO_FLAGS = {"--workspace", "--all", "--release", "--timings", "--profile"}
Q = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "tools/scripts/dev/q")
HEAVY_MSG = (
    "Heavy command: rerun with run_in_background: true wrapped as "
    "`tools/scripts/dev/q -s CMD` and continue other work. The completion "
    "notice then carries only the exit code, the last 5 lines and the log path; "
    "never cat or Monitor the whole log."
)
READ_MSG = (
    "File has over 400 lines: don't read it whole. Use the Read tool with offset/limit, "
    "the Grep tool, `just section FILE HEADING` or `just ctx show ...`."
)
LIMIT = 400
QUIET_CMDS = {"grep", "rg", "find", "python3", "python", "for", "while"}
SHELL_META = re.compile(r"[|;&<>`$()\n]|&&")
SLEEP_MSG = (
    "Don't poll with sleep: use run_in_background or the Monitor tool "
    "and wait for the notification."
)
DEV_MSG = (
    "Run cargo through the Nix dev shell: tools/scripts/dev/dev cargo ... "
    "(pinned rustc and Mesa; host toolchains fail Vulkan fixture boot)."
)
BARE_CARGO = {"build", "b", "test", "t", "nextest", "clippy", "check", "c", "bench"}
SPLIT = re.compile(r"&&|\|\||[;|\n&]")
ASSIGN = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*=")
WRAPPERS = {"time", "nice", "env", "exec", "command", "sudo"}
JOBS_MSG = "Builds always use all cores; do not limit jobs."
LIMIT_VARS = ("CARGO_BUILD_JOBS", "NEXTEST_TEST_THREADS", "RUST_TEST_THREADS")
POLL_LOOP = re.compile(r"\b(while|until)\b.*\bsleep\b", re.DOTALL)
SLEEP = re.compile(r"(?:^|[\s;&|(])sleep\s+([^;&|\n)]+)")
UNITS = {"": 1, "s": 1, "m": 60, "h": 3600, "d": 86400}


def sleep_seconds(args):
    total = 0.0
    for word in args.split():
        m = re.fullmatch(r"(\d+(?:\.\d+)?)([smhd]?)", word)
        if m:
            total += float(m.group(1)) * UNITS[m.group(2)]
        elif word == "infinity":
            return float("inf")
    return total


def words(segment):
    toks = segment.split()
    while toks:
        t = toks[0]
        if (
            ASSIGN.match(t)
            or t in WRAPPERS
            or t.endswith("tools/scripts/dev/dev")
            or t == "dev"
        ):
            toks = toks[1:]
        else:
            break
    return toks


def heavy_cargo(toks):
    rest = [t for t in toks[1:] if not t.startswith("+")]
    if not rest or rest[0] not in CARGO_HEAVY:
        return False
    args = rest[1:]
    if any(a in CARGO_FLAGS or a.startswith("--profile=") for a in args):
        return True
    pkgs = []
    for i, a in enumerate(args):
        if a in ("-p", "--package") and i + 1 < len(args):
            pkgs.append(args[i + 1])
        elif a.startswith("--package="):
            pkgs.append(a.split("=", 1)[1])
        elif a.startswith("-p") and len(a) > 2:
            pkgs.append(a[2:])
    return not pkgs or any(p in HEAVY_CRATES for p in pkgs)


def heavy(segment):
    toks = words(segment)
    if len(toks) < 2:
        return False
    cmd, sub = toks[0].rsplit("/", 1)[-1], toks[1]
    if cmd == "cargo":
        return heavy_cargo(toks)
    if cmd == "just":
        rest = [t for t in toks[1:] if not t.startswith("-")]
        name = rest[0] if rest else ""
        return name in ("stress", "session") or name.startswith("bench-")
    if cmd == "nix":
        return sub == "build" or toks[1:3] == ["flake", "check"]
    return False


def bare_cargo(segment):
    """A cargo build/test/clippy run with no dev wrapper, outside the dev shell."""
    if os.environ.get("STILRA_DEV_ENV"):
        return False
    toks = segment.split()
    while toks and (ASSIGN.match(toks[0]) or toks[0] in WRAPPERS):
        toks = toks[1:]
    if len(toks) < 2 or toks[0].rsplit("/", 1)[-1] != "cargo":
        return False
    rest = [t for t in toks[1:] if not t.startswith("+")]
    return bool(rest) and (rest[0] in BARE_CARGO or rest[0].endswith(("-test", "-build")))


def limits_jobs(segment):
    """A segment that sets a job or test-thread limit, or passes -j N / --jobs N to cargo or just."""
    toks = segment.split()
    cmd = None
    i = 0
    while i < len(toks):
        t = toks[i]
        name, _, value = t.partition("=")
        if ASSIGN.match(t):
            if name in LIMIT_VARS and (name == "CARGO_BUILD_JOBS" or value.isdigit()):
                return True
        elif t == "export" or t in WRAPPERS or t.endswith("tools/scripts/dev/dev") or t == "dev":
            pass
        else:
            cmd = t.rsplit("/", 1)[-1]
            args = toks[i + 1 :]
            break
        i += 1
    if cmd not in ("cargo", "just"):
        return False
    for j, a in enumerate(args):
        if re.fullmatch(r"(?:--jobs=|-j)\d+", a):
            return True
        if a in ("-j", "--jobs") and j + 1 < len(args) and args[j + 1].isdigit():
            return True
    return False


def line_count(path, cwd):
    try:
        with open(os.path.join(cwd or "", os.path.expanduser(path)), "rb") as f:
            return sum(1 for _ in f)
    except OSError:
        return 0


def whole_read(segment, cwd):
    """cat FILE or sed -n 'p'/'1,$p' FILE on a file over LIMIT lines."""
    try:
        toks = shlex.split(segment)
    except ValueError:
        return False
    if not toks or "<" in segment:
        return False
    if toks[0] == "cat":
        files = [t for t in toks[1:] if not t.startswith("-")]
        return any(line_count(f, cwd) > LIMIT for f in files)
    if toks[0] == "sed" and "-n" in toks:
        args = [t for t in toks[1:] if not t.startswith("-")]
        if len(args) < 2 or not re.fullmatch(r"(1,\$|\d+,\$|)p", args[0].replace(" ", "")):
            return False
        return any(line_count(f, cwd) > LIMIT for f in args[1:])
    return False


def git_parts(command):
    try:
        toks = shlex.split(command)
    except ValueError:
        return None
    if SHELL_META.search(command) or len(toks) < 2 or toks[0] != "git":
        return None
    return toks


def rewrite(command, cwd=None, background=False):
    """Return a quieter equivalent command, or None to leave it alone."""
    if background or "tools/scripts/dev/q" in command:
        return None
    toks = git_parts(command)
    if toks:
        sub, args = toks[1], toks[2:]
        if sub == "fetch" and not {"-q", "--quiet"} & set(args):
            return " ".join(shlex.quote(t) for t in [toks[0], sub, "-q", *args])
        if sub in ("show", "diff"):
            quiet = {"--full", "--stat", "--shortstat", "--numstat", "--name-only",
                     "--name-status", "--summary", "--check", "--quiet", "-q", "-s",
                     "--exit-code", "--no-patch", "--"}
            if quiet & set(args) or any(a.startswith("--stat") for a in args):
                return None
            if any(not a.startswith("-") and (":" in a or os.path.exists(os.path.join(cwd or "", a)))
                   for a in args):
                return None
            q = " ".join(shlex.quote(t) for t in args)
            return (f"git {sub} --stat {q}; git {sub} {q} | head -200; "
                    "echo '[hook] output capped at 200 lines; pass --full or a path for more'")
        return None
    if SHELL_META.search(command.replace("2>&1", "")) and not command.startswith(("for ", "while ")):
        return None
    first = command.split(None, 1)[0] if command.split() else ""
    if first in QUIET_CMDS:
        return f"{shlex.quote(os.path.normpath(Q))} bash -c {shlex.quote(command)}"
    return None


def verdict(command, background, cwd=None):
    if raw_read_in(command):
        return RAW_MSG
    if any(limits_jobs(s) for s in SPLIT.split(command)):
        return JOBS_MSG
    piped = re.search(r"\|\s*(head|tail|wc|grep|rg|sed|awk)\b", command)
    if not background and not piped and any(whole_read(s, cwd) for s in SPLIT.split(command)):
        return READ_MSG
    if any(bare_cargo(s) for s in SPLIT.split(command)):
        return DEV_MSG
    if not background:
        for m in SLEEP.finditer(command):
            if sleep_seconds(m.group(1)) > 10:
                return SLEEP_MSG
        if POLL_LOOP.search(command):
            return SLEEP_MSG
    if not background:
        parts = [s for s in SPLIT.split(command) if s.strip()]
        hv = next((s.strip() for s in parts if heavy(s)), None)
        if hv and len(parts) > 1:
            return (
                f"Heavy segment `{hv}` in a compound command: nothing in this command ran; "
                "run the light parts separately and the heavy part with run_in_background. "
                + HEAVY_MSG
            )
        if hv:
            return HEAVY_MSG
    return None


def main():
    try:
        data = json.load(sys.stdin)
        if data.get("tool_name") != "Bash":  # Monitor poll loops with sleep are the intended form
            return 0
        tool_input = data.get("tool_input") or {}
        command = str(tool_input.get("command") or "")
        background = bool(tool_input.get("run_in_background"))
        cwd = data.get("cwd") or os.getcwd()
        reason = verdict(command, background, cwd)
        new = None if reason else rewrite(command, cwd, background)
    except Exception:  # noqa: BLE001 - fail open
        return 0
    if new:
        out = {"hookSpecificOutput": {
            "hookEventName": "PreToolUse",
            "updatedInput": {**tool_input, "command": new},
        }}
        print(json.dumps(out))
        return 0
    if reason:
        print(reason, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
