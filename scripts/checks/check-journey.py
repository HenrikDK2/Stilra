"""Check desktop journey coverage directly against package and configuration sources."""

import ast
import re
import tomllib
import sys
from pathlib import Path


# Top-level config keys that are plain values, not blocks needing a journey surface.
SCALAR_SETTINGS = {
    "terminal",
    "launcher",
    "bell",
    "bell-flash",
    "focus-follows-mouse",
    "workspace-swipe",
    "keyboard-layouts",
    "keyboard-keymap",
    "allow-tearing",
    "nested-host-key",
    "profile-auto-dump",
    "inner",
    "outer",
    "name",
}


def coverage_map():
    """Return the text of every coverage-map part under docs/testing."""
    parts = sorted(Path("docs/testing").glob("journey-coverage-map-*.md"))

    return "\n".join(part.read_text() for part in parts)


def surfaces():
    action = Path("packages/wm/wm-core/src/action.rs").read_text().split("pub enum Action {")[1]

    for name in re.findall(r"^    ([A-Z]\w*)", action.split("\n}")[0], re.M):
        yield "action/" + name

    for manifest in Path("packages").rglob("Cargo.toml"):
        package = tomllib.loads(manifest.read_text())
        src = manifest.parent / "src"

        for binary in package.get("bin", []):
            yield "bin/" + binary["name"]

        if package.get("package", {}).get("autobins", True):
            if (src / "main.rs").exists() and not package.get("bin"):
                yield "bin/" + package["package"]["name"]

            for entry in (src / "bin").glob("*"):
                if entry.suffix == ".rs" or (entry / "main.rs").exists():
                    yield "bin/" + entry.stem

    portal = Path("packages/wm/wm-portal/data/wm.portal").read_text()

    for interface in re.search(r"^Interfaces=(.*)", portal, re.M)[1].split(";"):
        if interface:
            yield "portal/" + interface.rsplit(".", 1)[1]

    config = Path("docs/behavior/behavior-config.md").read_text()
    config = config.split("## Top-level settings\n")[1].split("\n## ")[0]

    for block in sorted(set(re.findall(r"`([a-z][\w-]*)(?: [^`=]*)?`", config)) - SCALAR_SETTINGS):
        yield "config/" + block


def spread(desktop, name):
    """Case names of a `**NAME` registry that desktop.py imports from a sibling module."""
    for item in desktop.body:
        if isinstance(item, ast.ImportFrom) and name in {alias.name for alias in item.names}:
            source = ast.parse(Path(f"scripts/journey/{item.module}.py").read_text())

            for entry in source.body:
                if isinstance(entry, ast.Assign) and entry.targets[0].id == name:
                    return [key.value for key in entry.value.keys]

    raise ValueError(f"{name}: registry not found")


def steps(include_guest=True):
    module = ast.parse(Path("scripts/journey/desktop.py").read_text())
    functions = {item.name for item in module.body if isinstance(item, ast.FunctionDef)}

    for item in module.body:
        if isinstance(item, ast.Assign) and isinstance(item.targets[0], ast.Name):
            if item.targets[0].id == "CASES":
                for key, handler in zip(item.value.keys, item.value.values, strict=True):
                    if key is None:
                        yield from spread(module, handler.id)
                        continue

                    if handler.id not in functions:
                        raise ValueError(f"{key.value}: missing handler {handler.id}")

                    yield key.value

    if not include_guest:
        return

    guest = Path("nix/tests/session.nix").read_text()
    yield from re.findall(r'\bwith subtest\("([^"]+)"\):', guest)


def main():
    known = set(steps())

    if sys.argv[1:2] == ["--list"]:
        hint = sys.argv[2] if len(sys.argv) > 2 else ""
        rows = coverage_map().splitlines()

        for case in sorted(steps(include_guest=False)):
            matches = [
                row.split("`")[1]
                for row in rows
                if row.startswith("| `") and row.endswith(f"| {case} |")
            ]

            if hint in case or any(hint in surface for surface in matches):
                print(f"{case}: {', '.join(matches)}")

        return False

    covered = set()
    errors = []

    for surface, step in re.findall(r"^\| `([^`]+)` \| (.*?) \|$", coverage_map(), re.M):
        if step not in known:
            errors.append(f"{surface}: unknown or missing step {step}")
        else:
            covered.add(surface)

    errors.extend(f"unmapped {surface}" for surface in sorted(set(surfaces()) - covered))

    for error in errors:
        print(f"journey coverage: {error}")

    return bool(errors)


if __name__ == "__main__":
    raise SystemExit(main())
