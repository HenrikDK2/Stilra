"""Benchmark command interaction flow."""

from flow_session import BIN


def bench():
    import json, os, subprocess, sys, tempfile
    from pathlib import Path

    with tempfile.TemporaryDirectory() as state:
        path = Path(state) / "focus.json"
        proc = subprocess.run(
            [
                BIN / "wm-bench",
                "latency",
                "--scenario",
                "focus",
                "--iterations",
                "4",
                "--output",
                path,
            ],
            env=dict(os.environ, WM_BENCH_SIZE="160x120"),
            check=True,
            stdout=subprocess.PIPE,
            text=True,
        )
        data = json.loads(path.read_text())
        assert data["requested"] == data["attempted"] == 4
        assert not data["failures"] and not data["malformed_lines"]
        assert set(data["metrics_ns"]) == {"dispatch", "key_frame", "send_frame"}

        for name, row in data["metrics_ns"].items():
            assert name in proc.stdout and row["n"] == 4
            assert 0 <= row["min"] <= row["p50"] <= row["p95"] <= row["p99"] <= row["max"]
