#!/usr/bin/env python3
"""Check real Nix source/derivation identities and each isolated Cargo graph."""

import argparse
import json
import os
import shutil
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

from package_source_assertions import EXPECTED_FAILURES, check_graphs, check_identities
from package_source_fixtures import create_cases
from package_source_timing import phase


def run(args, **kwargs):
    result = subprocess.run(args, text=True, capture_output=True, check=False, **kwargs)
    if result.returncode:
        raise RuntimeError(f"{args[0]} failed ({result.returncode}):\n{result.stderr}")
    return result.stdout


def snapshot_repository(root, destination):
    files = run(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=root)
    for relative in set(files.split("\0")) - {""}:
        source = root / relative
        if not source.exists() and not source.is_symlink():
            continue
        target = destination / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        if source.is_symlink():
            target.symlink_to(os.readlink(source))
        else:
            shutil.copy2(source, target)


def expression(root, cases, suffix):
    arguments = []
    for name, (directory, options) in cases.items():
        fields = " ".join(f"{key} = {json.dumps(value)};" for key, value in options.items())
        arguments.append(
            f"{json.dumps(name)} = inspect {{ "
            f"root = /. + {json.dumps(str(directory))}; {fields} }};"
        )
    return f"""
      let
        root = /. + {json.dumps(str(root))};
        flake = builtins.getFlake {json.dumps("path:" + str(root))};
        pkgs = import flake.inputs.nixpkgs {{
          system = "x86_64-linux"; config.allowUnfree = true;
        }};
        baseRust = (flake.inputs.rust-overlay.lib.mkRustBin {{}} pkgs)
          .fromRustupToolchainFile (root + "/nix/rust-toolchain.toml");
        inspect = args: import (root + "/nix/tests/package-source.nix")
          ({{ inherit pkgs baseRust; }} // args);
        cases = {{ {" ".join(arguments)} }};
      in {suffix}
    """


EVAL_SHARDS = 4


def evaluate_identities(base, cases):
    """Evaluate the cases in parallel `nix eval` shards, each with the baseline, and merge."""
    failures = " ".join(json.dumps(name) for name in sorted(EXPECTED_FAILURES))
    suffix = f"""
      let
        check = name: candidate:
          let value = builtins.addErrorContext ("component source fixture: " + name)
            (builtins.deepSeq candidate.snapshot candidate.snapshot);
          in if builtins.elem name [ {failures} ] then builtins.tryEval value
            else {{ success = true; inherit value; }};
      in builtins.deepSeq (check "baseline" cases.baseline)
        (builtins.mapAttrs check cases)
    """
    others = sorted(name for name in cases if name != "baseline")
    shards = [others[index::EVAL_SHARDS] for index in range(EVAL_SHARDS)]

    def evaluate(names):
        subset = {"baseline": cases["baseline"], **{name: cases[name] for name in names}}
        expr = expression(base, subset, suffix)
        return json.loads(
            run(["nix", "eval", "--impure", "--json", "--show-trace", "--expr", expr])
        )

    with ThreadPoolExecutor(max_workers=EVAL_SHARDS) as pool:
        parts = list(pool.map(evaluate, [names for names in shards if names]))
    merged = {}
    for part in parts:
        merged.update(part)
    return merged


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--identities-only",
        action="store_true",
        help="skip realizing Cargo/vendor inputs and graph comparisons",
    )
    parser.add_argument(
        "--identity-report",
        type=Path,
        metavar="PATH",
        help="write validated identities only, without certifying Cargo graphs or builds",
    )
    args = parser.parse_args()
    root = Path(__file__).resolve().parents[2]
    with (
        phase("source-checks"),
        tempfile.TemporaryDirectory(prefix="stilra-package-source-") as temporary,
    ):
        temporary = Path(temporary)
        base = temporary / "baseline"
        with phase("snapshot"):
            snapshot_repository(root, base)
        with phase("cases"):
            cases = create_cases(base, temporary)
        with phase("identity-evaluation"):
            results = evaluate_identities(base, cases)
        with phase("identity-assertions"):
            check_identities(results)
        if args.identity_report is not None:
            args.identity_report.write_text(
                json.dumps({"scope": "identities-only", "results": results}, indent=2) + "\n"
            )
        if not args.identities_only:
            tools = expression(base, {"baseline": cases["baseline"]}, "cases.baseline.tools")
            with phase("tool-realization"):
                run(["nix", "build", "--impure", "--no-link", "--expr", tools])
            with phase("cargo-graphs"):
                check_graphs(results["baseline"]["value"], temporary, run)
    print("Nix component source checks passed")


if __name__ == "__main__":
    main()
