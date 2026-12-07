"""Private PAM conversation fixture and lock policy checks."""

import re
import shlex
from contextlib import ExitStack
from itertools import islice

from session_io import log_lines
from visuals import deadline


def lock_command(desktop, binary, marker, protocol):
    helper = helper_for(desktop)
    protocol.touch()

    script = (
        f"LOCK_HELPER={shlex.quote(str(helper))} WAYLAND_DEBUG=client "
        f"exec {binary} >> {shlex.quote(str(marker))} "
        f"2>> {shlex.quote(str(protocol))}\n"
    )

    return script, helper


def check_password_cursor(desktop, protocol):
    desktop.step("keep the password selection cursor until release outside the field")
    # Locked output capture intentionally omits the private image and cursor.
    cursor = rb"wp_cursor_shape_device_v1@\d+\.set_shape\(\d+, (\d+)\)"
    release = rb"wl_pointer@\d+\.button, \(\d+, \d+, 272, 0\)"
    prior = protocol.read_bytes().count(b"\n")

    with ExitStack() as stack, deadline("lock pointer selection did not restore the arrow"):
        events = islice(log_lines(protocol, stack), prior, None)
        desktop.pointer("move 950 584")
        assert next(match[1] for line in events if (match := re.search(cursor, line))) == b"9"
        desktop.pointer("button left down", "move 710 584", "button left up")

        for line in events:
            if re.search(release, line):
                break

            assert not re.search(cursor, line), line

        assert next(match[1] for line in events if (match := re.search(cursor, line))) == b"1"


def helper_for(desktop):
    # Model both PAM operations in one transaction on a private account.
    helper = desktop.home / "check-journey-password"
    helper.write_text(
        "#!/usr/bin/env python3\nfrom pathlib import Path\nimport sys\n"
        "home = Path(__file__).parent\n"
        "assert sys.argv[1] == 'stilra-lock' and sys.argv[3:] == ['authenticate', 'acct_mgmt']\n"
        "answer = sys.stdin.buffer.read()\n"
        "matched = answer == b'journey\\n' or (not answer and (home / 'finger-match').exists())\n"
        "sys.exit(not matched or (home / 'account-denied').exists())\n"
    )
    helper.chmod(0o700)

    return helper


def check_fingerprint(desktop, lines, center, baseline):
    desktop.step("deny a matched fingerprint for a restricted account")
    finger = desktop.home / "finger-match"
    restricted = desktop.home / "account-denied"
    finger.touch()
    restricted.touch()
    desktop.key("Return")
    next(line for line in lines if line == b"denied\n")
    restricted.unlink()
    desktop.step("unlock with a PAM-approved fingerprint")
    desktop.key("Return")
    desktop.golden(center, baseline, tolerance=2)
    finger.unlink()
