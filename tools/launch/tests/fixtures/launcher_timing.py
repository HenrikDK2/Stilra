"""Flushed wall-clock observations for the real, stateful launcher fixture."""

import itertools
import json
import subprocess
import sys
import threading
import time
from contextvars import ContextVar

LABELS = frozenset(
    [
        "fixture",
        "launcher",
        "cargo",
        "workspace",
        "cleanup",
        "launch-contracts",
        "input-invalidation",
        "missing-inputs-and-environment",
        "configuration-selection",
        "build-script-and-mutation",
        "registry-corruption",
        "validation",
        "compiler",
        "warm",
        "shared-targets",
        "symlink-and-artifact-validation",
        "concurrent-launches",
        "unrelated-and-release-preservation",
        "compiler-prepare",
        "compiler-replacement",
        "compiler-native",
        "compiler-opaque",
        "compiler-redirected",
        "validation-patch",
        "validation-routes",
        "validation-compiler-selection",
        "validation-corrupt-stamps",
    ]
)
OPERATIONS = ("metadata", "build", "clean", "generate-lockfile", "version", "other")


def operation(value):
    if value in ("--version", "-V"):
        return "version"
    return value if value in OPERATIONS else "other"


def timestamp():
    try:
        return time.monotonic_ns()
    except OSError:
        return None


class Span:
    def __init__(self, timing, label, kind, fields=None, log=None):
        self.timing, self.log = timing, log
        with timing.lock:
            number = next(timing.numbers)
        parent = timing.current.get() or timing.group_span or timing.root
        self.fields = {
            "schema_version": 1,
            "id": number,
            "parent_id": parent.fields["id"] if parent else 0,
            "kind": kind,
            "label": label if label in LABELS else "other",
        } | (fields or {})
        self.exit_code = None

    def __enter__(self):
        self.token = self.timing.current.set(self)
        self.started = timestamp()
        self.emit("begin", self.started, outcome="running")
        return self

    def emit(self, event, now, **fields):
        row = self.fields | {"event": event, "monotonic_ns": now} | fields
        with self.timing.lock:
            try:
                print(
                    "launcher-fixture-timing " + json.dumps(row),
                    file=self.timing.output,
                    flush=True,
                )
            except (OSError, ValueError):
                pass

    def commands(self):
        if self.log is None:
            return {"cargo_category": "unattributed", "cargo_counts": None}
        try:
            commands = self.log.read_text().splitlines()
        except (OSError, UnicodeError):
            return {"cargo_category": "unavailable", "cargo_counts": None}
        counts = dict.fromkeys(OPERATIONS, 0)
        for command in commands:
            counts[operation(command)] += 1
        if counts["clean"] and counts["build"]:
            category = "clean-build"
        elif counts["build"]:
            category = "build"
        elif commands:
            category = "validation"
        else:
            category = "none"
        return {"cargo_category": category, "cargo_counts": counts}

    def __exit__(self, error_type, error, _traceback):
        try:
            finished = timestamp()
            fields = {
                "wall_seconds": None
                if finished is None or self.started is None
                else (finished - self.started) / 1e9,
                "outcome": "failed" if error_type else "ok",
            }
            if self.fields["kind"] == "launcher":
                fields.update(self.commands(), exit_code=self.exit_code)
            elif self.fields["kind"] == "cargo":
                if isinstance(error, subprocess.CalledProcessError):
                    self.exit_code = error.returncode
                elif self.exit_code is None and not error_type:
                    self.exit_code = 0
                fields["exit_code"] = self.exit_code
            self.emit("end", finished, **fields)
        finally:
            self.timing.current.reset(self.token)
        return False


class Timing:
    def __init__(self, output=None):
        self.output = sys.stderr if output is None else output
        self.lock = threading.Lock()
        self.numbers = itertools.count(1)
        self.current = ContextVar("launcher_fixture_timing", default=None)
        self.root = self.group_span = None

    def __enter__(self):
        self.root = Span(self, "fixture", "fixture")
        self.root.__enter__()
        return self

    def __exit__(self, error_type, error, traceback):
        if self.group_span:
            self.group_span.__exit__(error_type, error, traceback)
        self.root.__exit__(error_type, error, traceback)
        return False

    def group(self, label):
        if self.group_span:
            self.group_span.__exit__(None, None, None)
        self.group_span = Span(self, label, "group")
        self.group_span.__enter__()

    def phase(self, label):
        return Span(self, label, "phase")

    def launch(self, tool, log, expected_exit):
        fields = {
            "tool": tool if tool in ("dev", "bench", "launch") else "other",
            "expected_exit": expected_exit,
        }
        return Span(self, "launcher", "launcher", fields, log)

    def cargo(self, arguments):
        fields = {
            "cargo_operation": operation(arguments[0] if arguments else ""),
            "cargo_profile": "release" if "--release" in arguments else "default",
        }
        return Span(self, "cargo", "cargo", fields)

    def bindings(self):
        return {"fixture_phase": self.phase, "fixture_cargo": self.cargo}
