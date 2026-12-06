"""Verify that the server releases callbacks left on destroyed surfaces."""

import re
import subprocess


def verify(binary, env, timeout):
    # Real apps do not reliably destroy a surface with an uncommitted callback.
    command = subprocess.run(
        [binary, "surface-callbacks"],
        env=env | {"WAYLAND_DEBUG": "client"},
        capture_output=True,
        timeout=timeout,
        check=True,
    )
    callbacks = set(command.stdout.split())
    deleted = set(re.findall(rb"wl_display@1\.delete_id(?:, )?\((\d+)\)", command.stderr))

    if len(callbacks) != 16:
        raise RuntimeError(f"callback probe returned invalid IDs: {command.stdout!r}")

    if retained := callbacks - deleted:
        raise RuntimeError(f"destroyed surfaces retained {len(retained)} pending wl_callbacks")
