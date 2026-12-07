"""Read Git checkout identity and native Paseo workspace inventory."""

import json
import os
import shutil
import subprocess
from pathlib import Path


def run(*args, cwd=None, data=None, check=True):
    return subprocess.run(
        args, cwd=cwd, input=data, capture_output=True, text=True, timeout=150, check=check
    )


def git(*args, cwd=None, data=None):
    return run("git", *args, cwd=cwd, data=data).stdout.rstrip("\n")


def oid(ref):
    result = run("git", "show-ref", "--exists", ref, check=False)

    if result.returncode == 2:
        return None

    result.check_returncode()

    return git("show-ref", "--verify", "--hash", ref)


def ancestor(first, second):
    result = run("git", "merge-base", "--is-ancestor", first, second, check=False)

    if result.returncode == 1:
        return False

    result.check_returncode()

    return True


def paseo(*args):
    home = Path(os.environ.get("PASEO_HOME") or Path.home() / ".paseo").expanduser()
    supplied = os.environ.get("PASEO_CLI", "").strip()
    executable = shutil.which(supplied) if os.path.isabs(supplied) else None

    return json.loads(run(executable or "paseo", *args, "--home", str(home), "--json").stdout)


def worktrees():
    trees = {}

    for block in git("worktree", "list", "--porcelain", "-z").split("\0\0"):
        if block:
            fields = dict(line.partition(" ")[::2] for line in block.split("\0"))
            trees[Path(fields.pop("worktree"))] = fields

    return trees


def under(row, path):
    return Path(row["cwd"]).expanduser().resolve().is_relative_to(path)


def workspace_rows(path):
    return [row for row in paseo("workspace", "ls", "--background") if under(row, path)]


def agent_rows(path, workspace):
    return [
        row
        for row in paseo("ls", "--global", "--all")
        if row["workspaceId"] == workspace or under(row, path)
    ]


def settled_agent(path, record):
    agents = agent_rows(path, record["workspace"])

    if len(agents) != 1:
        raise ValueError("adoption requires a single assignment agent")

    agent = agents[0]

    if (
        agent["id"] != record["agent"]
        or agent["workspaceId"] != record["workspace"]
        or agent["status"] not in ("idle", "closed")
        or agent["archivedAt"]
        or agent.get("lastUserMessageAt") is not None
        or not agent["updatedAt"]
        or (agent.get("backgroundWork") or {}).get("count")
    ):
        raise ValueError("adoption requires the original idle agent")

    return agent["updatedAt"]


def regular(path):
    return not path.is_symlink() and path.is_file()


def directory(path):
    return not path.is_symlink() and path.is_dir()


def cargo_profile(path):
    if not directory(path):
        return False

    entries = {entry.name: entry for entry in path.iterdir()}

    if not any(regular(path / name) for name in (".cargo-lock", ".cargo-build-lock")):
        return False

    for name, entry in entries.items():
        if name in (".fingerprint", "build", "deps", "incremental") and directory(entry):
            continue

        if name == "examples" and directory(entry) and not any(entry.iterdir()):
            continue

        if not regular(entry):
            return False

        if name in (".cargo-lock", ".cargo-build-lock", ".cargo-artifact-lock"):
            continue

        if name.endswith(".d") and regular(path / name[:-2]):
            continue

        if name + ".d" in entries and os.access(entry, os.X_OK):
            with entry.open("rb") as binary:
                if binary.read(4) == b"\x7fELF":
                    continue

        if (
            name.startswith("lib")
            and name.endswith(".rlib")
            and entry.with_suffix(".d").name in entries
        ):
            with entry.open("rb") as library:
                if library.read(8) == b"!<arch>\n":
                    continue

        return False

    return True


def cargo_target(path):
    if not directory(path):
        return False

    for entry in path.iterdir():
        if entry.name in (".seed-head", ".rustc_info.json", "CACHEDIR.TAG") and regular(entry):
            continue

        if (
            entry.name == "lint"
            and directory(entry)
            and all(item.name == "results.json" and regular(item) for item in entry.iterdir())
        ):
            continue

        if entry.name in ("flow", "debug", "release") and cargo_profile(entry):
            continue

        return False

    return True


def ignored_cache(root, name):
    path = root / name

    if name == ".target/":
        return cargo_target(path)

    if name == ".ruff_cache/" and directory(path):
        return all(
            (entry.name in (".gitignore", "CACHEDIR.TAG") and regular(entry))
            or (
                directory(entry)
                and all(part.isdecimal() for part in entry.name.split("."))
                and all(item.name.isdecimal() and regular(item) for item in entry.iterdir())
            )
            for entry in path.iterdir()
        )

    if path.name == "__pycache__" and directory(path):
        return all(regular(entry) and entry.suffix == ".pyc" for entry in path.iterdir())

    return False


def clean(path, ref, sha):
    tracked = git("ls-files", "--stage", cwd=path)
    admin = Path(git("rev-parse", "--absolute-git-dir", cwd=path))
    changes = git(
        "--no-optional-locks",
        "status",
        "--porcelain",
        "-z",
        "--untracked-files=normal",
        "--ignored=matching",
        "--ignore-submodules=none",
        cwd=path,
    )

    return (
        git("symbolic-ref", "HEAD", cwd=path) == ref
        and git("rev-parse", "HEAD", cwd=path) == sha
        and all(
            change.startswith("!! ") and ignored_cache(path, change[3:])
            for change in changes.split("\0")
            if change
        )
        and not any(line.startswith("160000 ") for line in tracked.splitlines())
        and all(
            not (admin / name).exists()
            for name in (
                "MERGE_HEAD",
                "CHERRY_PICK_HEAD",
                "REVERT_HEAD",
                "rebase-merge",
                "rebase-apply",
                "sequencer",
                "BISECT_LOG",
            )
        )
    )


def native_worktree(path):
    marker = Path(
        git("rev-parse", "--path-format=absolute", "--git-path", "paseo/worktree.json", cwd=path)
    )

    if not marker.is_file():
        return False

    metadata = json.loads(marker.read_text())

    return (
        metadata.get("version") in (1, 2)
        and not metadata.get("worktreeManagerPluginId")
        and not metadata.get("untrustedSource")
        and not (metadata.get("changeRequestLookupTarget") or {}).get("changeRequestNumber")
    )


def identity(path):
    stat = Path(git("rev-parse", "--absolute-git-dir", cwd=path)).stat()
    return [stat.st_dev, stat.st_ino]
