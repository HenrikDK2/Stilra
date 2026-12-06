"""Content keys for suites that passed the gate on main."""

import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import stat
import subprocess
import sys


RUNTIME_TOOLS = (
    "bash",
    "bsdtar",
    "cargo",
    "dbus-daemon",
    "dbus-run-session",
    "fc-list",
    "fc-match",
    "foot",
    "git",
    "grim",
    "just",
    "python3",
    "rustc",
    "rustdoc",
    "sh",
    "taskset",
    "weston",
    "wlr-randr",
    "wtype",
)
EXTERNAL_FIXTURES = (
    "DBUS_TEST_SESSION_CONFIG",
    "FONTCONFIG_FILE",
    "FONTCONFIG_PATH",
    "LD_LIBRARY_PATH",
    "LD_PRELOAD",
    "VK_DRIVER_FILES",
    "VK_ICD_FILENAMES",
    "VK_LAYER_PATH",
    "XDG_CONFIG_DIRS",
    "XDG_DATA_DIRS",
    "XKB_CONFIG_ROOT",
)
SUITE_OUTPUTS = (
    "WM_FLOW_TIMINGS",
    "WM_FLOW_PHASES",
    "OSD_FRAME_DIR",
    "PANEL_SHOTS_DIR",
    "PICKER_DUMP",
    "STILRA_GREETER_SCREENSHOT",
)


def git(*args):
    return subprocess.check_output(["git", *args], stderr=subprocess.DEVNULL)


def suite_environment():
    env = os.environ.copy()

    for name in ("_", "SHLVL", "CODEX_TOOL_CALL_ID"):
        env.pop(name, None)

    scratch = env.get("NIX_BUILD_TOP", "")

    # Each Nix shell gets a fresh scratch directory on the same filesystem.
    if re.fullmatch(r"/tmp/nix-shell\.[A-Za-z0-9]+", scratch):
        for name in ("NIX_BUILD_TOP", "TEMP", "TEMPDIR", "TMP", "TMPDIR"):
            if env.get(name) == scratch:
                env[name] = "/tmp/nix-shell"

    return env


def main_inputs():
    if git("symbolic-ref", "-q", "HEAD").strip() != b"refs/heads/main":
        return None

    if git("status", "--porcelain", "--untracked-files=normal"):
        return None

    return tuple(Path(os.fsdecode(path)) for path in git("ls-files", "-z").split(b"\0") if path)


def add_files(digest, paths):
    stamps = {}

    for path in sorted(set(paths)):
        if not path.is_file():
            raise OSError(f"{path} is not a regular file")

        with path.open("rb") as source:
            info = os.fstat(source.fileno())
            digest.update(os.fsencode(path) + b"\0")

            if path.is_symlink():
                digest.update(os.fsencode(os.readlink(path)) + b"\0")

            digest.update(f"{info.st_mode}:{info.st_size}\0".encode())
            file_hash = hashlib.file_digest(source, "sha256").digest()
            digest.update(file_hash)

            stamp = source_stamp(info)

            if source_stamp(path.stat()) != stamp:
                raise OSError(f"{path} changed while hashing")

            stamps[path] = stamp

    return stamps


def add_external(digest):
    paths = [
        Path("/bin/sh"),
        Path("/etc/vulkan/icd.d"),
        Path("/run/current-system"),
        Path("/run/opengl-driver"),
        Path("/usr/share/vulkan/icd.d"),
    ]
    paths.extend(Path(path) for name in RUNTIME_TOOLS if (path := shutil.which(name)))

    for name in EXTERNAL_FIXTURES:
        paths.extend(Path(path) for path in os.environ.get(name, "").split(":") if path)

    for path in sorted(set(paths)):
        resolved = path.resolve()
        digest.update(os.fsencode(path) + b"\0" + os.fsencode(resolved) + b"\0")

        # Nix store paths identify immutable inputs, including their transitive dependencies.
        if resolved.is_relative_to("/nix/store") or not resolved.exists():
            continue

        if resolved.is_dir():
            add_files(digest, (entry for entry in resolved.rglob("*") if entry.is_file()))
        else:
            add_files(digest, (resolved,))


def source_stamp(info):
    return info.st_dev, info.st_ino, info.st_ctime_ns, info.st_mtime_ns, info.st_size


def flow_executables(directory):
    return tuple(
        entry
        for folder in (directory, directory / "examples")
        for entry in folder.iterdir()
        if entry.is_file() and entry.stat().st_mode & stat.S_IXUSR
    )


def test_artifacts(messages):
    return tuple(
        Path(name)
        for line in messages.splitlines()
        if (record := json.loads(line)).get("reason") == "compiler-artifact"
        for name in record["filenames"]
        if Path(name).suffix not in {".d", ".rmeta"}
    )


class PassedSuites:
    def __init__(self, target, *, enabled):
        self.directory = target / ".stilra-check-passed"
        self.pending = []
        # Hit or miss per suite, reported by the gate in its summary line.
        self.outcomes = []
        self.inputs = None

        if enabled and not any(os.environ.get(name) for name in SUITE_OUTPUTS):
            try:
                self.inputs = main_inputs()
            except (OSError, subprocess.CalledProcessError):
                pass

        self.base = self.snapshot() if self.inputs else None
        self.enabled = self.base is not None

    def snapshot(self):
        digest = hashlib.sha256()
        env = suite_environment()
        host = (os.uname(), os.getuid())
        digest.update(json.dumps([env, host], sort_keys=True).encode())
        digest.update(os.fsencode(os.getcwd()))

        try:
            add_external(digest)
            add_files(digest, self.inputs)
        except OSError as error:
            print(f"check cache unavailable: {error}", file=sys.stderr)
            return None

        return digest

    def key(self, suite, cpus, files):
        if not self.enabled or not files:
            return None

        digest = self.base.copy()
        digest.update(repr((suite, sorted(cpus))).encode())

        try:
            stamps = add_files(digest, files)
        except OSError as error:
            print(f"check cache unavailable: {error}", file=sys.stderr)
            return None

        return suite, digest.hexdigest(), stamps

    def hit(self, key):
        if key is None:
            return False

        suite, digest, _ = key
        matched = (self.directory / f"{suite}-{digest}").is_file()
        self.outcomes.append(f"cache {suite} {'hit' if matched else 'miss'}")

        return matched

    def passed(self, key):
        if key is not None:
            self.pending.append(key)

    def commit(self):
        if not self.pending:
            return

        try:
            if main_inputs() != self.inputs:
                return

            refreshed = self.snapshot()

            if refreshed is None or refreshed.digest() != self.base.digest():
                return

            self.directory.mkdir(parents=True, exist_ok=True)

            for suite, digest, stamps in self.pending:
                if all(source_stamp(path.stat()) == stamp for path, stamp in stamps.items()):
                    (self.directory / f"{suite}-{digest}").touch(exist_ok=True)
        except (OSError, subprocess.CalledProcessError) as error:
            print(f"check cache could not record pass: {error}", file=sys.stderr)
