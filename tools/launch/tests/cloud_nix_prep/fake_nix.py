"""Deterministic command responses; these are not real Nix store operations."""

import fcntl
import json
import subprocess
import time
from contextlib import contextmanager
from pathlib import Path

PATH_A = "/nix/store/" + "0" * 32 + "-input-a-source"
PATH_B = "/nix/store/" + "1" * 32 + "-input-b-source"
PATH_SOURCE = "/nix/store/" + "2" * 32 + "-fixture-source"
WRONG = "/nix/store/" + "3" * 32 + "-wrong-source"


@contextmanager
def state(root):
    with (root / "state.json").open("r+") as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        current = json.load(handle)
        yield current
        handle.seek(0)
        json.dump(current, handle)
        handle.truncate()


class NixResults:
    def __init__(self, root, mode):
        self.root, self.mode, self.revisions = root, mode, {}

    def record(self, args):
        with (self.root / "calls.jsonl").open("a") as log:
            fcntl.flock(log, fcntl.LOCK_EX)
            log.write(json.dumps(args) + "\n")

    def run(self, args, **kw):
        args = list(args)
        self.record(args)
        status, out, error = 0, "", ""
        if args[:2] == ["nix", "eval"]:
            out = PATH_B if "hash-b" in args[-1] else PATH_A
            if self.mode == "eval-fails":
                status, out = 1, ""
            elif self.mode == "eval-empty":
                out = ""
        elif args[:2] == ["nix-store", "--check-validity"]:
            with state(self.root) as current:
                status = 0 if all(path in current["valid"] for path in args[2:]) else 1
        elif args[:2] == ["nix", "build"]:
            if self.mode == "delay":
                time.sleep(0.2)
            if self.mode == "dry-run-fails":
                status, error = 1, "error: fixture evaluation failed\n"
            else:
                with state(self.root) as current:
                    if PATH_SOURCE not in current["valid"]:
                        error = "these 1 derivations will be built:\n  /nix/store/source.drv\n"
        elif args[:3] == ["nix", "derivation", "show"]:
            out = json.dumps(self.derivations())
        elif args[:2] == ["nix-store", "--add-fixed"]:
            revision = self.revisions[args[-1]]
            out = {"a": PATH_A, "b": PATH_B, "source": PATH_SOURCE}[revision]
            if self.mode == "mismatch":
                out = WRONG
            with state(self.root) as current:
                current["valid"] = sorted(set(current["valid"]) | {out})
        elif args[:2] == ["git", "init"]:
            Path(kw["cwd"], ".git").mkdir()
        elif args[:2] == ["git", "fetch"]:
            self.revisions[str(kw["cwd"])] = args[-1]
        elif args[0] != "git":
            raise AssertionError(args)
        if args[:3] == ["nix", "derivation", "show"]:
            if self.mode == "query-fails":
                status, error = 1, "fixture derivation query failed"
            elif self.mode == "query-invalid":
                out = "{incomplete fixture JSON"
            elif self.mode == "query-empty":
                out = "{}"
        if kw.get("check") and status:
            raise subprocess.CalledProcessError(status, args, out, error)
        return subprocess.CompletedProcess(args, status, out, error)

    def derivations(self):
        attributes = {
            "githubBase": "github.com",
            "owner": "fixture",
            "repo": "source",
            "rev": "source",
        }
        shown = {
            "/nix/store/source.drv": {
                "name": "fixture-source",
                "env": attributes,
                "outputs": {
                    "out": {}
                    if self.mode == "missing-output"
                    else {"path": PATH_SOURCE}
                },
            }
        }
        # A complete graph also contains sources outside the existing archive preparation rules.
        excluded = (
            {"githubBase": "other.example"},
            {"fetchSubmodules": True},
            {"forceFetchGit": True},
            {"stripRoot": False},
        )
        for index, variant in enumerate(excluded):
            shown[f"/nix/store/excluded-{index}.drv"] = {
                "name": "excluded",
                "env": attributes | variant,
                "outputs": {"out": {}},
            }
        return shown
