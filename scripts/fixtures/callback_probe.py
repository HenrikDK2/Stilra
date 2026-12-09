"""Exercise callback lifetime and fixed-refresh pacing."""

import re
import subprocess
from bisect import bisect_left
from contextlib import ExitStack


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


def verify_callback_loop(env, timeout, cycles=64):
    """A desynchronized subsurface committing only frame callbacks keeps getting them.

    These commits take the callback-only fast path; with WM_TEST_VERIFY_COMMIT the wm also
    runs the full path for each and aborts if the two disagree.
    """
    command = ["wm-bench", "surface", "callback-loop"]

    with subprocess.Popen(command, env=env, stdout=subprocess.PIPE) as process:
        try:
            done = 0

            while done < cycles:
                line = process.stdout.readline()

                if not line:
                    raise RuntimeError(f"callback loop exited after {done} cycles")

                if match := re.match(rb"cycles (\d+)", line):
                    done = int(match.group(1))
        finally:
            process.terminate()
            process.wait(timeout)


def pacing_trials(client, send, receive, count, requested=True):
    """Redraw via input after syncing an optional callback-only commit."""
    receive(client, "shown")

    for _ in range(count):
        start = send("a" if requested else "b")
        receive(client, "synced")
        pressed = send("c")
        committed = None
        callbacks = []

        while committed is None or len(callbacks) < 1 + requested:
            event = receive(client)

            if event.startswith("commit "):
                committed = int(event.split()[1])
            elif event.startswith("callback "):
                callbacks.append(int(event.split()[1]))

        yield start, pressed, committed, callbacks


def pacing_rows(trace, trials):
    flips = sorted(int(value) for _, event, value in trace if event == "present_kernel_ns")
    vblanks = sorted(int(value) for _, event, value in trace if event == "kms-vblank-ns")

    return [
        dict(
            previous=flips[bisect_left(flips, start) - 1],
            standalone=next((stamp for stamp in vblanks if start <= stamp <= callbacks[-1]), None),
            present=flips[bisect_left(flips, committed)],
            start=start,
            pressed=pressed,
            committed=committed,
            callbacks=callbacks,
        )
        for start, pressed, committed, callbacks in trials
    ]


def pacing_journey(env):
    with ExitStack() as stack:

        def start(args, **kwargs):
            process = subprocess.Popen(["wm-bench", *args], stdout=subprocess.PIPE, **kwargs)
            stack.callback(process.wait, 4)
            stack.callback(process.terminate)

            return process

        keyboard = start(["stream"], env=env, stdin=subprocess.PIPE)
        # Reuse imported buffers to keep full-output uploads out of the paint window.
        client = start(
            ["surface", "pacing-frames", "fullscreen"],
            env=env | {"WM_BENCH_BUFFER": "gpu", "VK_LOADER_LAYERS_DISABLE": "*"},
        )

        def receive(process, expected=None):
            for value in process.stdout:
                line = value.decode().strip()

                if expected is None or line == expected:
                    return line

            raise RuntimeError(f"pacing fixture exited while waiting for {expected}")

        def send(key):
            keyboard.stdin.write(f"{key}\n".encode())
            keyboard.stdin.flush()

            return int(receive(keyboard))

        receive(keyboard, "ready")
        return list(pacing_trials(client, send, receive, 16))


def verify_pacing(trace, trials):
    rows = pacing_rows([line.split(maxsplit=2) for line in trace.splitlines()], trials)
    early = [
        row
        for row in rows
        if row["standalone"] is not None and row["standalone"] - row["committed"] > 4_000_000
    ]
    assert early, "no redraw reached the compositor before the callback vblank's paint window"
    assert any(abs(row["present"] - row["standalone"]) < 1_000 for row in early), (
        "callback vblank blocked every early redraw until the following refresh"
    )
