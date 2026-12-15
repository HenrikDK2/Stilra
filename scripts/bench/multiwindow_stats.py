"""Phase resource readings and scene checks for the multiwindow fixture."""

import os
import time
from pathlib import Path


def stats(pid):
    root = Path(f"/proc/{pid}")
    user, system = map(
        int, (root / "stat").read_text().rsplit(")", 1)[1].split()[11:13]
    )
    rate = os.sysconf("SC_CLK_TCK")
    workers = 0
    for task in (root / "task").iterdir():
        try:
            if (task / "comm").read_text().startswith("llvmpipe-"):
                workers += sum(
                    map(
                        int,
                        (task / "stat").read_text().rsplit(")", 1)[1].split()[11:13],
                    )
                )
        except FileNotFoundError:
            continue
    values = {
        k: int(v.split()[0])
        for raw in (root / "smaps_rollup").read_text().splitlines()[1:]
        for k, v in [raw.split(":", 1)]
        if k in ("Pss", "Rss")
    }
    return dict(
        cpu=(user + system) / rate,
        user=user / rate,
        system=system / rate,
        workers=workers / rate,
        **values,
    )


def checkpoint(scene, frame):
    # The scene barrier waits for animation and pending GPU work to finish.
    snap = scene()
    rows = [r.split() for r in frame.read_text().splitlines()]
    return (
        int(rows[0][1]),
        {int(r[1]): list(map(int, r[2:])) for r in rows if r[0] == "window"},
        {int(r[2]): int(r[3]) for r in rows if r[0] == "visible"},
        snap["visible"],
    )


def measure(label, action, pids, scene, frame, emit):
    start, geometry, commits, apps = checkpoint(scene, frame)
    before = [stats(pid) for pid in pids]
    start_time = time.monotonic()
    action()
    elapsed = time.monotonic() - start_time
    end = [stats(pid) for pid in pids]
    for first, last, name in zip(before, end, ("wm", "panel")):
        emit(
            phase=label,
            process=name,
            seconds=elapsed,
            cpu_s=last["cpu"] - first["cpu"],
            user_s=last["user"] - first["user"],
            system_s=last["system"] - first["system"],
            llvmpipe_s=last["workers"] - first["workers"],
            pss_kib=last["Pss"],
            rss_kib=last["Rss"],
        )

    finish, layout, completed, visible = checkpoint(scene, frame)
    if label != "lifecycle" and (layout != geometry or visible != apps):
        raise RuntimeError((label, geometry, layout, apps, visible))
    emit(
        coverage=label,
        frames_to_rest=finish - start,
        layout=layout,
        visible=visible,
        commits={k: v - commits[k] for k, v in completed.items() if k in commits},
    )
