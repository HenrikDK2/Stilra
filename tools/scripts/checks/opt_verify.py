#!/usr/bin/env python3
"""Run the affected tests, journeys and wm-pixels scenes with every opt! switch on and both
branches compared (STILRA_OPT=all STILRA_OPT_VERIFY=all); on failure bisect to the culprit.

Never used in timing runs: verify mode runs both branches.
"""

import argparse
import os
import shlex
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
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


def switch_names():
    out = subprocess.run(
        [str(ROOT / "tools/scripts/dev/stilra-dev"), "opt", "list"],
        capture_output=True,
        text=True,
        check=True,
    ).stdout
    return sorted({line.split("\t")[1] for line in out.splitlines() if "\t" in line})


def pixels_applicable(paths):
    """Whether the wm-pixels scenes can be affected by `paths` (no paths: whole tree).

    Journey and test files, docs and tooling cannot change rendered pixels."""

    def inert(path):
        parts = Path(path).parts
        return (
            "tests" in parts
            or parts[:1] in (("docs",), ("tools",))
            or Path(path).suffix in (".md", ".py", ".sh")
        )

    return not paths or not all(inert(p) for p in paths)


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


def run(command, names):
    spec = ",".join(names)
    env = dict(os.environ, STILRA_OPT=spec, STILRA_OPT_VERIFY=spec)
    if command[-1] == "PIXEL_DIR":  # wm-pixels.py needs a fresh folder per run
        command = [*command[:-1], tempfile.mkdtemp(prefix="opt-verify-") + "/pixels"]
        env = pixel_env(env)
    return subprocess.run(command, cwd=ROOT, env=env, check=False).returncode == 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--switches", help="comma list; default every opt! site")
    parser.add_argument(
        "--no-pixels", action="store_true", help="skip the wm-pixels scenes"
    )
    parser.add_argument(
        "paths", nargs="*", help="changed paths, as for `just affected`"
    )
    args = parser.parse_args()
    names = args.switches.split(",") if args.switches else switch_names()
    if not names:
        print("opt-verify: no opt! sites; nothing to verify")
        return 0
    status = 0
    for command in steps(args.paths, not args.no_pixels):
        print(f"opt-verify: {shlex.join(command)} with {','.join(names)}", flush=True)
        if run(command, names):
            continue
        status = 1
        if not run(command, []):
            print("opt-verify: fails with no switches on; not caused by an opt! switch")
            continue
        if run(command, names):
            print(
                "opt-verify: failed once, passed on rerun; not attributed to any switch"
            )
            continue
        culprit = bisect(
            lambda subset, command=command: not run(command, subset), names
        )
        if len(names) > 1 and culprit == names:
            print(
                "opt-verify: failure needs switches from several groups; "
                f"no single culprit in {shlex.join(command)}"
            )
            continue
        print(f"opt-verify: culprit {','.join(culprit)} in {shlex.join(command)}")
    return status


if __name__ == "__main__":
    sys.exit(main())
