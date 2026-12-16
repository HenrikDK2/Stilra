"""Intercept execution to check complete warm validation and canonical lock ownership."""

import fcntl
import json
import os
import runpy
import subprocess
import sys
from pathlib import Path


class Stopped(Exception):
    """Stop an inert probe at the execution or validation boundary."""


def locked(directory):
    path = Path(directory) / ".stilra-launchers/lock"
    if not path.exists():
        return False
    with path.open("a") as handle:
        try:
            fcntl.flock(handle, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return True
        fcntl.flock(handle, fcntl.LOCK_UN)
        return False


class Probe:
    def __init__(self, root, target, state, fixture):
        namespace = runpy.run_path(
            str(Path(root) / "tools/scripts/dev/lib/launcher_cache.py")
        )
        self.main = namespace["main"]
        self.globals = self.main.__globals__
        self.inputs = namespace["inputs"]
        self.current = self.inputs.current
        self.acquire = namespace["lock"]
        self.validation = namespace["validate"]
        self.root, self.target = root, target
        self.saved = json.loads(Path(state).read_text())
        self.environment = dict(os.environ)
        self.environment["OLDPWD"] = self.environment.get("PWD", os.getcwd())
        self.environment["PWD"] = root
        # Rebase only the child's process environment; never execute this in-memory stamp.
        self.saved["environment"] = self.inputs.digest(self.environment)
        assert self.saved["version"] == self.inputs.VERSION
        assert self.saved["eligible"] is True
        assert self.current(self.saved, root, self.environment)
        assert "tomllib" not in sys.modules
        self.alias, self.other = Path(fixture) / "alias", Path(fixture) / "A"
        self.other.mkdir(parents=True)
        self.alias.symlink_to(target)
        self.full_checks = self.identity_checks = 0
        original_identity = self.inputs.identity

        def identity(path):
            self.identity_checks += 1
            return original_identity(path)

        self.inputs.identity = identity
        self.inputs.current = self.checked
        self.inputs.read_json = lambda _path: self.saved
        sys.argv = [
            str(Path(root) / "tools/scripts/dev/lib/launcher_cache.py"),
            root,
            "stilra-dev",
        ]

    def checked(self, saved, root, environment):
        self.full_checks += 1
        assert locked(self.other if self.mode == "alias" else self.target)
        result = self.current(saved, root, environment)
        assert result is (self.mode != "stale")
        return result

    def execute(self, binary, arguments):
        assert self.mode != "stale", "stale input reached execution"
        assert self.full_checks == 1 and self.identity_checks > 0
        assert not arguments and binary == self.saved["binary"][0]
        assert locked(self.target) and not locked(self.other)
        assert "tomllib" not in sys.modules
        if self.mode == "alias":
            assert self.reselected, "execution preceded canonical lock reselection"
        self.executed = True
        raise Stopped

    def validate(self, root, tool, environment, stack):
        assert self.mode != "warm", "eligible explicit target entered Cargo validation"
        assert root == self.root and tool == "dev" and environment == self.environment
        assert not locked(self.other) and not locked(self.target)
        self.reselected = True
        if self.mode == "stale":
            raise Stopped
        selected = self.acquire(stack, [str(self.alias), str(self.alias)])
        assert selected == [self.target]
        assert locked(self.target) and not locked(self.other)
        return self.saved["binary"][0]

    def alias_lock(self, stack, directories):
        self.alias.unlink()
        self.alias.symlink_to(self.other)
        selected = self.acquire(stack, directories)
        assert selected == [str(self.other)] and locked(self.other)
        self.alias.unlink()
        self.alias.symlink_to(self.target)
        return selected

    def run(self, mode):
        self.mode = mode
        self.full_checks = self.identity_checks = 0
        self.executed = self.reselected = False
        self.globals.update(execute=self.execute, validate=self.validate)
        try:
            self.main()
        except Stopped:
            pass
        assert self.full_checks == 1 and self.identity_checks > 0
        assert self.executed is (mode != "stale")
        assert self.reselected is (mode != "warm")
        assert not locked(self.target) and not locked(self.other)

    def scenarios(self):
        self.run("warm")
        binary = self.saved["binary"]
        self.saved["binary"] = [binary[0], []]
        self.run("stale")
        self.saved["binary"] = binary
        os.environ["CARGO_TARGET_DIR"] = str(self.alias)
        self.environment["CARGO_TARGET_DIR"] = str(self.alias)
        self.saved.update(
            target=str(self.alias),
            build_directory=str(self.alias),
            environment=self.inputs.digest(self.environment),
            routes=self.inputs.routes(self.root, self.environment),
        )
        # The current schema and full inventory must pass before introducing B -> A -> B.
        assert self.saved["eligible"] is True
        assert self.current(self.saved, self.root, self.environment)
        self.globals["lock"] = self.alias_lock
        self.run("alias")
        self.cached_selection()

    def cached_selection(self):
        self.globals["lock"] = self.acquire
        self.globals["topology"] = lambda *_args: [str(self.alias), str(self.alias)]

        def change_after_scan(saved, root, environment):
            assert locked(self.target) and self.current(saved, root, environment)
            self.alias.unlink()
            self.alias.symlink_to(self.other)
            return True

        self.inputs.current = change_after_scan
        denied = False
        with self.globals["ExitStack"]() as stack:
            try:
                self.validation(self.root, "dev", self.environment, stack)
            except self.globals["ChangedInputs"]:
                denied = True
        assert denied and not locked(self.target) and not locked(self.other)
        self.alias.unlink()
        self.alias.symlink_to(self.target)
        self.inputs.current = self.current
        with self.globals["ExitStack"]() as stack:
            binary = self.validation(self.root, "dev", self.environment, stack)
            assert binary == self.saved["binary"][0] and locked(self.target)


def check(root, base, call, stamp, environment):
    target = base / "warm target"
    settings = {"CARGO_TARGET_DIR": str(target)}
    data, _, _ = call(extra=settings)
    assert stamp(target)["eligible"]
    state = next((target / ".stilra-launchers").glob("*/dev.json"))
    child = subprocess.run(
        [
            sys.executable,
            "-I",
            "-S",
            __file__,
            str(root),
            str(target),
            str(state),
            str(base / "warm boundary"),
        ],
        cwd=data["cwd"],
        env=environment | settings,
        text=True,
        capture_output=True,
        check=False,
    )
    assert child.returncode == 0, (child.stdout, child.stderr)
    assert not call(extra=settings)[1]


if __name__ == "__main__":
    Probe(*sys.argv[1:]).scenarios()
