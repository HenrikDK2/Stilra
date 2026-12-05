"""Direct capture consent when either side disconnects."""

import time

from policy_flow import ASK, OUTPUT, TOPLEVELS, Client, capture_rows, consents, request_frame
from share_portal import portal_session


def policy_portal_lost():
    """A portal that exits while asking denies the held session."""
    with portal_session(env={**ASK, "WM_TEST_TIME_SCALE": "40"}) as (s, portal):
        portal.ok("ready")
        client = Client(s, "policy-ext")
        assert request_frame(client, portal) == [OUTPUT]
        start = time.monotonic_ns()
        portal.exit()
        client.expect("session 0 stopped")
        client.expect("frame 0 failed")
        portal.connect()
        first = time.monotonic_ns() - start

        start = time.monotonic_ns()
        portal.exit()
        portal.connect()
        second = time.monotonic_ns() - start

        portal.ok("ready")
        start = time.monotonic_ns()
        portal.exit()
        portal.connect()
        reset = time.monotonic_ns() - start
        trace = s.finish()

    assert 25_000_000 <= first < 50_000_000 <= second, (first, second)
    assert 25_000_000 <= reset < 50_000_000, reset
    assert ["capture-stop", "id=1", "reason=denied"] in capture_rows(trace), trace


def policy_cancelled():
    """A client that leaves while asked cancels its dialog."""
    with portal_session(env=ASK) as (s, portal):
        portal.ok("ready")
        s.client(60)
        listing = Client(s, "policy-list")
        listing.expect("list bound 0")
        assert consents(portal) == [TOPLEVELS]
        listing.exit()

        # The second poll's roundtrip delivers events sent during the first.
        assert "consent-cancelled" in portal.poll() + portal.poll()
        s.finish()
