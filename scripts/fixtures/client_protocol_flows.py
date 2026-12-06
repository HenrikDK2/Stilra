"""Client convenience protocol flows: cursor shape, activation, fractional scale, toplevel icons,
input methods."""

import subprocess as sp

from flow_session import BIN, HELPER, line, session


def pointer_stream(s):
    process = s.process([BIN / "wm-bench", "pointer"], stdin=sp.PIPE, stdout=sp.PIPE)
    line(process.stdout, rb"^ready$")

    def send(*args):
        process.stdin.write((" ".join(map(str, args)) + "\n").encode())
        process.stdin.flush()

        return int(line(process.stdout, rb"^\d+$"))

    return send


def drag_window(dock, size="320x240"):
    env = {"WM_BENCH_COMPOSE": "1", "WM_BENCH_SIZE": size} if size != "320x240" else None

    with session("--size", size, config="animations = off\n", env=env) as s:
        pointer = pointer_stream(s)
        client = s.process(
            [HELPER, "proto-toplevel-drag", "dock" if dock else "detach"],
            stdin=sp.PIPE,
            stderr=sp.PIPE,
        )
        line(client.stderr, b"^drag ready$")
        pointer("move", 40, 40)
        pointer("button", "left", "down")
        line(client.stderr, b"^drag enter$")
        line(client.stderr, b"^drag mapped$")
        first_motion = pointer("move", 170, 100)
        s.frame((180, 110, 224), (191, 111, 224), (192, 111, 144))
        pointer("move", 220, 140)
        s.frame((230, 150, 224))
        drop = pointer("button", "left", "up")

        if dock:
            line(client.stderr, b"^drag docked$")

        line(client.stderr, b"^drag dropped$")
        pointer("move", 80, 80)
        s.frame((230, 150, 144))
        client.stdin.close()
        assert client.wait() == 0
        s.finish()
        trace = (s.path / "trace").read_text().splitlines() if env else []
        return [
            int(value)
            for timestamp, _, value in (row.split() for row in trace if " compose-ns " in row)
            if first_motion <= int(timestamp) < drop
        ]
