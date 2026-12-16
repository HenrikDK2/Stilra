"""Claude Code PreToolUse hook for Bash: heavy commands run in the background, no sleep polling.

Exit 2 with a stderr reason blocks the call; any other outcome allows it (fail open).
"""

import json
import os
import re
import sys

HEAVY_CRATES = {"wm", "stilra-wm", "stilra-bench"}
CARGO_HEAVY = {"build", "b", "test", "t", "nextest", "clippy", "check", "c", "bench"}
CARGO_FLAGS = {"--workspace", "--all", "--release", "--timings", "--profile"}
HEAVY_MSG = (
    "Heavy command: rerun with run_in_background: true and continue other work; "
    "you will be notified when it finishes."
)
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


def verdict(command, background):
    if any(limits_jobs(s) for s in SPLIT.split(command)):
        return JOBS_MSG
    if any(bare_cargo(s) for s in SPLIT.split(command)):
        return DEV_MSG
    for m in SLEEP.finditer(command):
        if sleep_seconds(m.group(1)) > 10:
            return SLEEP_MSG
    if not background and POLL_LOOP.search(command):
        return SLEEP_MSG
    if not background and any(heavy(s) for s in SPLIT.split(command)):
        return HEAVY_MSG
    return None


def main():
    try:
        data = json.load(sys.stdin)
        if data.get("tool_name") != "Bash":
            return 0
        tool_input = data.get("tool_input") or {}
        reason = verdict(
            str(tool_input.get("command") or ""),
            bool(tool_input.get("run_in_background")),
        )
    except Exception:  # noqa: BLE001 - fail open
        return 0
    if reason:
        print(reason, file=sys.stderr)
        return 2
    return 0


if __name__ == "__main__":
    sys.exit(main())
