"""Portal dialog captures and the direct-capture consent prompt."""

import shutil
import subprocess
from pathlib import Path

from captures import capture, enabled as capturing
from flow_session import line
from portal_feedback import portal_button
from visuals import config_edit


def capture_dialog(desktop, name):
    """Capture a centered portal dialog once its card differs from the scrim corner."""
    if capturing():
        capture(
            desktop.until_frame(
                lambda frame: (
                    frame.pixel(frame.width // 2, frame.height // 2)
                    != frame.pixel(frame.width - 4, 4)
                )
            ),
            name,
        )


def direct_consent(desktop):
    desktop.step("deny direct capture after exercising consent buttons and remember choices")
    # Imported here: portal_cases imports this module.
    from portal_cases import next_overlay

    policy = "\napp flow-client {\n share-direct = ask\n}\n"
    wm = Path(shutil.which("wm", path=desktop.env["PATH"]))

    with (
        config_edit(desktop, lambda config: config + policy),
        subprocess.Popen(
            [wm.parent / "examples/flow-client", "policy-ext"],
            env=desktop.env,
            stdin=subprocess.PIPE,
            stderr=subprocess.PIPE,
        ) as client,
    ):
        try:
            with next_overlay(desktop, "wm-share") as mapped:
                client.stdin.write(b"s\n")
                client.stdin.flush()
                line(client.stderr, rb"session 0 ready")
                client.stdin.write(b"f 0\n")
                client.stdin.flush()
                line(client.stderr, rb"frame 0 requested")
                mapped()

            capture_dialog(desktop, "consent-rest")

            # Content-sized card (logical): remember segments at y 459-491, Deny 807-895 and
            # Allow 903-1027 at y 511-543; Allow fills with the accent once armed.
            for x in (707, 836, 963):
                portal_button(desktop, x, 475)

            portal_button(desktop, 851, 527)
            desktop.until_frame(lambda frame: frame.pixel(1060, 596) == (245, 165, 36))
            portal_button(desktop, 965, 527)
            desktop.pointer("move 979 606", "button left down", "button left up")
            line(client.stderr, rb"frame 0 failed")
        finally:
            client.terminate()
