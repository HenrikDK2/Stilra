#!/usr/bin/env python3
"""Run the affected tests, journeys and wm-pixels scenes with every opt! switch on and both
branches compared (STILRA_OPT=all STILRA_OPT_VERIFY=all); on failure bisect to the culprit.

Without PATH the changed paths are those vs origin/dev plus the working tree. Only switches with
an opt!/opt_pick! site in a changed file are turned on (fast pre-push); `--all-switches` turns on
every switch and `--switches a,b` names them. `--profile` reads
a profiler.json for per-switch hit counts.

Never used in timing runs: verify mode runs both branches.
"""

import argparse
import json
import os
import re
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
BASE = "origin/dev"
# Lavapipe shipped in the Claude cloud image, for hosts with neither Nix nor the native package set.
CLOUD_IMAGE_ICDS = ("/opt/lavapipe/lvp_icd.json",)


def bisect(fails, names):
    """Smallest failing subset by halving; `fails(subset)` reruns the failing case."""
    while len(names) > 1:
        half = len(names) // 2
        first, second = names[:half], names[half:]
        if fails(first):
            names = first
        elif fails(second):
            names = second
        else:
            break  # the failure needs switches from both halves
    return names


def git_lines(*args):
    out = subprocess.run(
        ["git", *args], cwd=ROOT, capture_output=True, text=True, check=True
    ).stdout
    return out.splitlines()


def changed_paths():
    """Paths changed vs origin/dev (committed on HEAD), in the working tree, or untracked."""
    found = set()
    for args in (
        ("diff", "--name-only", f"{BASE}...HEAD"),
        ("diff", "--name-only", "HEAD"),
        ("ls-files", "--others", "--exclude-standard"),
    ):
        found.update(git_lines(*args))
    return sorted(found)


def touched_switches(paths):
    """Switch names with an opt!/opt_pick! site in the changed `paths` (Rust files that still exist)."""
    files = [p for p in paths if p.endswith(".rs") and (ROOT / p).is_file()]
    if not files:
        return []
    text = subprocess.run(
        ["git", "grep", "-hoE", r'opt(_pick)?!\("[^"]+"', "--", *files],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    ).stdout
    return sorted({m[2] for m in re.finditer(r'(opt|opt_pick)!\("([^"]+)"', text)})


def gate_only(names):
    """Switches with an opt! gate but no opt_pick! branch: side effects, measured not compared."""
    text = subprocess.run(
        [
            "git",
            "grep",
            "-hoE",
            r'opt(_pick)?!\("[^"]+"',
            "--",
            "*.rs",
            ":!libs/platform/sys/src/opt.rs",
        ],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    ).stdout
    gates, picks = set(), set()
    for match in re.finditer(r'(opt|opt_pick)!\("([^"]+)"', text):
        (picks if match[1] == "opt_pick" else gates).add(match[2])
    return sorted(set(names) & (gates - picks))


def profile_hits(path):
    """Entries per switch name from a profiler.json `opt_switches` list (sites summed)."""
    hits = {}
    data = json.loads(Path(path).read_text(encoding="utf-8"))
    for site in data.get("opt_switches", []):
        hits[site["name"]] = hits.get(site["name"], 0) + int(site.get("hits", 0))
    return hits


def switch_names():
    out = subprocess.run(
        [str(ROOT / "tools/scripts/dev/stilra-dev"), "opt", "list"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    return sorted({line.split("\t")[1] for line in out.splitlines() if "\t" in line})


def pixels_applicable(paths):
    """Whether the wm-pixels scenes can be affected by `paths`.

    Journey and test files, docs and tooling cannot change rendered pixels."""

    def inert(path):
        parts = Path(path).parts
        return (
            "tests" in parts
            or parts[:1] in (("docs",), ("tools",))
            or Path(path).suffix in (".md", ".py", ".sh")
        )

    return not all(inert(p) for p in paths)


def steps(paths, pixels):
    out = subprocess.run(
        [str(ROOT / "tools/scripts/dev/stilra-dev"), "affected", *paths],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    found = [shlex.split(line) for line in out.splitlines() if line.startswith("just ")]
    if pixels and not pixels_applicable(paths):
        print("opt-verify: wm-pixels not applicable to these paths; skipped")
    elif pixels:
        found.append(["python3", "tools/scripts/checks/wm-pixels.py", "PIXEL_DIR"])
    return found


def lavapipe_manifest(env):
    """The lavapipe ICD manifest: Nix shell (WM_APPS_MESA), native cloud env (VK_ADD_DRIVER_FILES) or the cloud image."""
    mesa = env.get("WM_APPS_MESA")
    found = (
        sorted(Path(mesa, "share/vulkan/icd.d").glob("lvp_icd*.json")) if mesa else []
    )
    found += [
        Path(p) for p in env.get("VK_ADD_DRIVER_FILES", "").split(":") if "lvp_icd" in p
    ]
    found += [Path(p) for p in CLOUD_IMAGE_ICDS if Path(p).is_file()]
    return str(found[0]) if found else None


def pixel_env(env):
    """The Vulkan environment wm-pixels.py demands (CI sets the same), derived where unset."""
    env = dict(env, VK_LOADER_LAYERS_DISABLE="*")
    if not env.get("VK_DRIVER_FILES") and (icd := lavapipe_manifest(env)):
        env["VK_DRIVER_FILES"] = icd
    return env


def vulkan_driver(env):
    """The ICD the wm-pixels steps load (software lavapipe is simulated, not GPU evidence)."""
    driver = pixel_env(env).get("VK_DRIVER_FILES")
    if not driver:
        return "none (loader default)"
    return driver + (" (lavapipe, simulated)" if "lvp_icd" in driver else "")


def run(command, names, workdir):
    """Run `command` with `names` on (both branches compared); returns (passed, log path)."""
    spec = ",".join(names)
    env = dict(os.environ, STILRA_OPT=spec, STILRA_OPT_VERIFY=spec)
    if command[-1] == "PIXEL_DIR":  # wm-pixels.py needs a fresh folder per run
        pixels = tempfile.mkdtemp(prefix="pixels-", dir=workdir)
        command = [*command[:-1], pixels + "/pixels"]
        env = pixel_env(env)
    fd, log = tempfile.mkstemp(prefix="run-", suffix=".log", dir=workdir)
    with os.fdopen(fd, "w", encoding="utf-8") as out:
        code = subprocess.run(
            command,
            cwd=ROOT,
            env=env,
            stdout=out,
            stderr=subprocess.STDOUT,
            check=False,
        ).returncode
    return code == 0, log


def check(command, names, workdir):
    """Classify one step. Returns (status, log, culprit, all_off_passed); all_off_passed is
    None when the all-off baseline did not run. Statuses: PASS, PRE-EXISTING (also fails with
    every switch off), FLAKY (passed on rerun), FAIL (culprit from bisection)."""
    ok, log = run(command, names, workdir)
    if ok:
        return "PASS", log, [], None
    off_ok, _ = run(command, [], workdir)
    if not off_ok:
        return "PRE-EXISTING", log, [], False
    if run(command, names, workdir)[0]:
        return "FLAKY", log, [], True
    culprit = bisect(lambda subset: not run(command, subset, workdir)[0], names)
    return "FAIL", log, culprit, True


def verdict(failed, warnings, gates):
    """One verdict line and the exit code; failed items name the step and its log."""
    if failed:
        more = f" (+{len(failed) - 1} more)" if len(failed) > 1 else ""
        return 1, f"opt-verify verdict: FAIL, {failed[0]}{more}"
    if gates:
        return 0, (
            "opt-verify verdict: NEEDS MEASUREMENT, "
            f"{', '.join(gates)} (opt! gate only, no opt_pick! branch to compare)"
        )
    if warnings:
        return 0, f"opt-verify verdict: WARN, exit 0; {'; '.join(warnings)}"
    return 0, "opt-verify verdict: PASS"


def describe(command, status, culprit, log):
    """Text for one non-passing step: the step, why, and its log path."""
    why = {
        "FAIL": (
            f"culprit {','.join(culprit)}"
            if len(culprit) == 1
            else "no single culprit, needs several switches"
        ),
        "FLAKY": "failed once, passed on rerun",
    }[status]
    return f"{shlex.join(command)} ({why}), log {log}"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--switches", help="comma list; default the switches in changed files"
    )
    parser.add_argument(
        "--all-switches", action="store_true", help="turn on every opt! switch"
    )
    parser.add_argument(
        "--no-pixels", action="store_true", help="skip the wm-pixels scenes"
    )
    parser.add_argument("--profile", help="profiler.json for per-switch hit counts")
    parser.add_argument(
        "paths", nargs="*", help="changed paths; default vs origin/dev and the tree"
    )
    args = parser.parse_args()
    print(f"opt-verify: vulkan driver {vulkan_driver(os.environ)}", flush=True)
    paths = args.paths or changed_paths()
    if not paths:
        print("opt-verify verdict: PASS (no changed paths vs origin/dev)")
        return 0
    if args.switches:
        names = args.switches.split(",")
    elif args.all_switches:
        names = switch_names()
    else:
        names = sorted(set(touched_switches(paths)) & set(switch_names()))
        print(f"opt-verify: switches in changed files: {','.join(names) or 'none'}")
    if not names:
        print(
            "opt-verify verdict: PASS (no opt! switches touched; --all-switches for all)"
        )
        return 0
    workdir = tempfile.mkdtemp(prefix="opt-verify-")
    results = []
    for command in steps(paths, not args.no_pixels):
        print(f"opt-verify: {shlex.join(command)}", flush=True)
        status, log, culprit, off = check(command, names, workdir)
        results.append((command, status, log, culprit, off))
        print(f"opt-verify:   {status}", flush=True)
    if not results:
        print("opt-verify verdict: PASS (no affected steps; no switch exercised)")
        return 0
    passed = sum(r[1] == "PASS" for r in results)
    baseline = [r[4] for r in results if r[4] is not None]
    print(
        f"opt-verify: switches on {passed}/{len(results)} steps pass; "
        f"all off {sum(baseline)}/{len(baseline)} baseline runs pass"
    )
    failed = [
        describe(c, s, k, lg) for c, s, lg, k, _ in results if s in ("FAIL", "FLAKY")
    ]
    pre = [shlex.join(c) for c, s, *_ in results if s == "PRE-EXISTING"]
    warnings = []
    if pre:
        warnings.append(
            f"{len(pre)} pre-existing, also fail with all switches off: "
            + ", ".join(pre)
        )
        print("opt-verify: warning: " + warnings[-1])
    if args.profile:
        hits = profile_hits(args.profile)
        print("opt-verify: hits " + " ".join(f"{n}={hits.get(n, 0)}" for n in names))
        zero = [n for n in names if hits.get(n, 0) == 0]
        if zero:
            warnings.append(f"0 hits for {','.join(zero)}")
            print("opt-verify: warning: 0 hits for " + ", ".join(zero))
    gates = gate_only(names)
    code, line = verdict(failed, warnings, gates)
    print(line)
    return code


if __name__ == "__main__":
    sys.exit(main())
