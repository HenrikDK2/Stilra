"""Check the command line the stress runner recorded for one run."""

import re

CACHED_SCRIPT = 'umask 077; source "$1"; shift; exec "$@"'
DEVENV = "/home/stress/repository/.target/stilra-stress-build/devenv"
ENV_FILE = re.compile(re.escape(DEVENV) + r"/[0-9a-f]{32}\.sh")


def inner_command(command, workload, index):
    """The command inside the pinned dev environment, or an assertion error.

    Accepted: `nix develop .` (fresh evaluation) or the cached `nix print-dev-env` script
    sourced by the exact umask 077 wrapper.
    """
    if command[:3] == ["nix", "develop", "."]:
        inner = command
    else:
        assert command[:3] == ["bash", "-c", CACHED_SCRIPT], command
        assert command[3] == "bench-stress-ref", command
        assert ENV_FILE.fullmatch(command[4]), command
        inner = command[5:]
    assert inner[-len(workload) - 4 :] == [
        "just",
        "bench-stress",
        *workload,
        "--out",
        f".target/stress/run-{index:03}",
    ], command
    return inner
