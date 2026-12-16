#!/usr/bin/env python3
"""Load the real preparation script with isolated command and filesystem state."""

import importlib.machinery
import importlib.util
import sys
from contextlib import nullcontext
from pathlib import Path
from unittest.mock import patch

from fake_nix import NixResults

sys.dont_write_bytecode = True
ROOT, MODE, ACTION = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
SCRIPTS = Path(__file__).resolve().parents[4] / "tools/scripts/dev"
sys.path.insert(0, str(SCRIPTS / "lib"))
loader = importlib.machinery.SourceFileLoader(
    "prep_under_test", str(SCRIPTS / "cloud-nix-prep")
)
module = importlib.util.module_from_spec(
    importlib.util.spec_from_loader(loader.name, loader)
)
loader.exec_module(module)
module.ROOT = ROOT
module.STAMP = ROOT / ".target/dev-env/cloud-nix-prep.stamp"
module.NIX_CONF = ROOT / ".config/nix/nix.conf"
module.CA = ROOT / "proxy-ca"

if ACTION == "key":
    failure = {"key-read-fails": "open", "key-walk-fails": "iterdir"}.get(MODE)
    context = (
        patch.object(
            Path, failure, side_effect=PermissionError("fixture input failure")
        )
        if failure
        else nullcontext()
    )
    with context:
        print(module.stamp_key(f"{ROOT}#devShells.x86_64-linux.default"))
else:
    sys.argv = ["cloud-nix-prep"] + (
        ["--configure-only"] if ACTION == "configure" else []
    )
    commands = NixResults(ROOT, MODE)
    with patch.object(module.subprocess, "run", commands.run):
        if MODE == "replace-fails":
            with patch(
                "os.replace", side_effect=OSError("fixture publication failure")
            ):
                module.main()
        else:
            module.main()
