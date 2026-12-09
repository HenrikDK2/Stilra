"""Large SHM commits copied off the wm event loop, raced by the client (C1b).

Each case maps a tiled `flow-client shm-race-<case>` window on lavapipe, so its full-damage
commits (about 4 MB) copy on the wm's copy thread while the client destroys, resizes or
truncates the pool, destroys the buffer or surface, or commits again. Every case checks that
the copy path ran (`shm-copy` trace), that the screen ends at the last commit's gray where one
is shown, and that no copy keeps staging afterwards (`shm-copy-held` back to 0).

The copy thread is opt-in (`STILRA_SHM_COPY_THREAD=1`); `default_path` runs the burst without
it and checks that no commit left the event loop and the screen still shows the last commit.
"""

import subprocess as sp

from flow_session import HELPER, line, session

SIZE = "1280x800"
CENTER = (640, 400)
# Final gray per case; `None` where no window stays mapped.
CASES = {
    "burst": 200,
    "destroy-buffer": 160,
    "resize": 220,
    "truncate": None,
    "destroy-surface": None,
}


def held(trace):
    """Copies still holding staging at the end of the session."""
    counts = [int(row[1]) for row in trace if row[0] == "shm-copy-held"]

    return counts[-1] if counts else 0


def race(case, threaded=True):
    """Run one race case; returns the client's `race done` detail and the wm trace."""
    env = {"WM_VK_RENDER_NODE": "0", "STILRA_SHM_COPY_THREAD": "1" if threaded else None}

    with session("--size", SIZE, "--renderer", "vulkan", env=env) as s:
        client = s.process([HELPER, f"shm-race-{case}"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(client.stderr, b"race ready")
        done = line(client.stderr, b"race done").split()
        gray = CASES[case]

        if gray is not None:
            s.frame((*CENTER, gray))

        client.stdin.close()
        assert client.wait(timeout=30) == 0 or case == "truncate", case

        # A later window still maps and shows: the wm survived the race.
        s.client(90)
        trace = s.finish()

    copied = any(row[0] == "shm-copy" for row in trace)
    assert copied == threaded, f"{case}: off-loop copies {copied}, switch {threaded}"
    assert held(trace) == 0, f"{case}: {held(trace)} copies kept their staging"

    return (done[3].decode() if len(done) > 3 else ""), trace


def default_path():
    """Without the switch every commit copies inline, as before C1b."""
    race("burst", threaded=False)
    print("shm race default path: inline")


def races():
    default_path()

    for case in CASES:
        detail, trace = race(case)
        print(f"shm race {case}: {detail or 'ok'}")

        if case == "burst":
            # A newer commit cancels a queued copy and copies its damage; both apply in one
            # dispatch, so the superseded one is discarded, never shown without its pixels.
            assert any(row[0] == "shm-copy-superseded" for row in trace), "nothing superseded"
            # Six back-to-back commits: the newest is presented, older ones may be replaced.
            assert len(detail) == 6 and detail[-1] == "p" and "d" in detail, detail
