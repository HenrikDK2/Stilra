"""Explain component inputs and compare Nix selection with locked Cargo metadata."""

import argparse
import json
from pathlib import Path
import subprocess

from package_source_timing import PACKAGES


def scopes():
    expression = """
      packages:
        let components = builtins.filter (name: packages.${name} ? sourceScope)
          (builtins.attrNames packages);
        in builtins.listToAttrs (map (name: {
          inherit name; value = packages.${name}.sourceScope;
        }) components)
    """
    return json.loads(
        subprocess.check_output(
            [
                "nix",
                "eval",
                "--no-write-lock-file",
                "--json",
                ".#packages.x86_64-linux",
                "--apply",
                expression,
            ]
        )
    )


def check(selection, metadata):
    """Nix can also include resource owners outside Cargo's dependency graph."""
    if set(selection) != PACKAGES:
        raise ValueError(f"component inventory changed: {sorted(set(selection) ^ PACKAGES)}")
    root = Path(metadata["workspace_root"])
    packages = {p["name"]: p for p in metadata["packages"]}
    members = {Path(p["manifest_path"]).parent: p for p in packages.values()}
    for name, scope in selection.items():
        if not scope["filtered"]:
            if not scope["fallback"]:
                raise ValueError(f"{name}: unexplained full source")
            print(f"{name}: full source ({', '.join(scope['fallback'])})")
            continue
        required = set()
        pending = [Path(packages[crate]["manifest_path"]).parent for crate in scope["crates"]]
        while pending:
            member = pending.pop()
            if member in required:
                continue
            required.add(member)
            for dep in members[member]["dependencies"]:
                if dep["kind"] in (None, "build") and dep.get("path"):
                    pending.append(Path(dep["path"]))
        paths = {str(path.relative_to(root)) for path in required}
        missing = paths.difference(scope["selected"])
        if missing:
            raise ValueError(f"{name}: missing Cargo members: {sorted(missing)}")
        print(f"{name}: covers {len(required)} Cargo members")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("component", nargs="?", choices=sorted(PACKAGES))
    args = parser.parse_args()
    selection = scopes()
    if args.component:
        print(json.dumps(selection[args.component], indent=2))
    else:
        check(
            selection,
            json.loads(
                subprocess.check_output(
                    [
                        "cargo",
                        "metadata",
                        "--locked",
                        "--offline",
                        "--format-version",
                        "1",
                        "--no-deps",
                    ]
                )
            ),
        )


if __name__ == "__main__":
    main()
