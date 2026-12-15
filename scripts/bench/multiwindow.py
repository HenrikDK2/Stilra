"""Measure WM and panel in a disposable, offline headless fixture."""

import json
import os
import signal
import subprocess as sp
import time
from collections import Counter
from pathlib import Path

if not Path("/etc/stilra/headless-fixtures").is_file() or Path.home() != Path(
    "/tmp/test"
):
    raise SystemExit("Run through scripts/bench/multiwindow in a disposable sandbox")
home = Path.home()
frame = home / "scene"
roles = "panel,foot,firefox,firefox-esr,org.mozilla.firefox,files,image-viewer,mousepad,org.xfce.mousepad"
clock = time.monotonic
children = []
expected = {
    "firefox": {"firefox-esr", "firefox", "org.mozilla.firefox"},
    "footA": {"foot"},
    "footB": {"foot"},
    "editor": {"mousepad", "org.xfce.mousepad"},
    "files": {"files"},
    "viewer": {"image-viewer"},
}


def emit(**row):
    print(json.dumps(row), flush=True)


def launch(*args):
    p = sp.Popen(args, stdin=sp.DEVNULL, stdout=sp.DEVNULL)
    children.append(p)
    return p


def start():
    home.mkdir(mode=0o700)
    os.chdir(home)
    os.environ.update(
        XDG_RUNTIME_DIR=str(home),
        WAYLAND_DISPLAY="wm-test",
        NO_AT_BRIDGE="1",
        GDK_BACKEND="wayland",
        MOZ_ENABLE_WAYLAND="1",
        SHELL="/bin/sh",
        WM_TEST_STRESS=roles + "|",
        WM_TEST_VIRTUAL_INPUT="/build/wm-bench",
        WM_TEST_COMPANIONS="off",
        WM_TEST_ANIMATIONS="on",
        STILRA_BENCH_SHM_PREAD="1",
        WM_PORTAL="",
        WM_TEST_IDLE="off",
        LP_NUM_THREADS="2",
        DBUS_SYSTEM_BUS_ADDRESS="unix:path=/tmp/no-system",
        PULSE_SERVER="unix:/tmp/no-pulse",
    )
    config = home / ".config/stilra"
    config.mkdir(parents=True)
    (config / "config").write_text("panel = on\n")
    (home / "draft.txt").write_text("Stilra desktop\n")
    (home / "page.html").write_text("<title>Stilra</title><p>Local page</p>")
    (home / "folder").mkdir()
    sp.run(["convert", "-size", "320x200", "xc:#fa8b23", "sample.png"], check=True)
    if os.getenv("POINTER_FOCUS") == "wire":
        os.environ["WAYLAND_DEBUG"] = "server"
    wm = launch(
        "wm",
        "--backend",
        "headless",
        "--socket",
        "wm-test",
        "--size",
        "1920x1080",
        "--dump",
        frame,
    )
    deadline = clock() + 30
    while not (home / "wm-test").exists() and wm.poll() is None and clock() < deadline:
        time.sleep(0.05)
    time.sleep(1)
    return wm


def scene():
    frame.unlink(missing_ok=True)
    wm.send_signal(signal.SIGUSR1)
    deadline = clock() + 10
    while not frame.exists():
        if wm.poll() is not None or clock() > deadline:
            raise RuntimeError("no scene")
        time.sleep(0.01)
    rows = [r.split() for r in frame.read_text().splitlines()]
    windows = {int(r[1]): int(r[2]) for r in rows if r[0] == "window"}
    return {
        "workspace": int(rows[0][2]),
        "focus": int(rows[0][3]),
        "windows": windows,
        "panel": any(r[0] == "panel" for r in rows),
        "visible": {
            int(r[2]): roles.split(",")[int(r[1])] for r in rows if r[0] == "visible"
        },
    }


def wait(condition):
    deadline = clock() + 40
    while True:
        snap = scene()
        if condition(snap):
            return snap
        if clock() > deadline:
            raise RuntimeError(snap)
        time.sleep(0.1)


def key(combo):
    sp.run(["wm-bench", "key", combo], check=True, timeout=5, stdout=sp.DEVNULL)


def switch(workspace):
    key(f"Super+{workspace}")
    return wait(lambda s: s["workspace"] == workspace)


def app(workspace, role):
    if role == "firefox":
        profile = home / f"profile{workspace}"
        profile.mkdir()
        (profile / "user.js").write_text(
            'user_pref("browser.aboutwelcome.enabled", false);\n'
            'user_pref("browser.shell.checkDefaultBrowser", false);\n'
        )
        return launch(
            "firefox-esr",
            "--offline",
            "--new-instance",
            "--no-remote",
            "--profile",
            profile,
            (home / "page.html").as_uri(),
        )
    if role.startswith("foot"):
        pipe = home / f"{role}{workspace}"
        pipe.unlink(missing_ok=True)
        os.mkfifo(pipe)
        return launch(
            "foot",
            "sh",
            "-c",
            """exec 3<>"$1"
while read -r line <&3; do printf '\\033]2;%s\\007' "$line"; done""",
            "sh",
            pipe,
        )
    if role == "editor":
        return launch("mousepad", "--disable-server", home / "draft.txt")
    if role == "files":
        return launch("files", home / "folder")
    return launch("image-viewer", home / "sample.png")


def add(workspace, role, count):
    p = app(workspace, role)
    snap = wait(lambda s: len(s["windows"]) == count or p.poll() not in (0, None))
    if p.poll() not in (0, None) or snap["windows"].get(snap["focus"]) != workspace:
        raise RuntimeError((role, p.poll(), snap))
    if snap["visible"].get(snap["focus"]) not in expected[role]:
        raise RuntimeError((role, snap))
    emit(
        mapped=role,
        workspace=workspace,
        count=count,
        observed=snap["visible"].get(snap["focus"]),
    )
    return snap["focus"]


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


def phase(label, action):
    before = [stats(pid) for pid in pids]
    start_time = clock()
    action()
    elapsed = clock() - start_time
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


def populate():
    count = 0
    for workspace in range(1, 5):
        switch(workspace)
        for role in ["firefox", "footA", "editor", "files", "viewer", "footB"]:
            count += 1
            add(workspace, role, count)
    switch(1)
    validate()


def validate():
    snap = scene()
    if not snap["panel"] or Counter(snap["windows"].values()) != {
        i: 6 for i in range(1, 5)
    }:
        raise RuntimeError(snap)
    emit(verified=snap)


def titles():
    for index in range(20):
        for i in range(1, 5):
            fd = os.open(home / f"footA{i}", os.O_WRONLY | os.O_NONBLOCK)
            with os.fdopen(fd, "w") as pipe:
                print(f"Title {index}", file=pipe)
        time.sleep(0.1)


def focus():
    focused = set()
    for _ in range(4):
        for key_name in ("Left", "Right", "Up", "Down"):
            key(f"Super+{key_name}")
            time.sleep(0.15)
            focused.add(scene()["focus"])
    if len(focused - {0}) < 2:
        raise RuntimeError("no verified focus change")
    emit(focused=sorted(focused))


def switches():
    for i in [2, 3, 4, 1] * 3:
        t = clock()
        switch(i)
        emit(workspace=i, confirmation_ms=(clock() - t) * 1000)
        time.sleep(0.35)


def lifecycle():
    initial = scene()
    victim = initial["focus"]
    if initial["visible"].get(victim) != "foot":
        raise RuntimeError(initial)
    key("Super+Shift+2")
    wait(lambda s: s["windows"].get(victim) == 2)
    switch(2)
    wait(lambda s: s["focus"] == victim)
    key("Super+Shift+1")
    wait(lambda s: s["windows"].get(victim) == 1)
    switch(1)
    wait(lambda s: s["focus"] == victim)
    key("Super+d")
    wait(lambda s: len(s["windows"]) == 23 and victim not in s["windows"])
    if add(1, "footB", 24) == victim:
        raise RuntimeError("expected a newly mapped terminal")


wm = start()
snap = wait(lambda s: s["panel"] and not s["windows"])
emit(initial=snap)
panel = next(
    int(path.parent.name)
    for path in Path("/proc").glob("[0-9]*/comm")
    if path.read_text().strip() == "panel"
)
pids = [wm.pid, panel]
populate()
time.sleep(3)
if os.getenv("POINTER_FOCUS"):
    import pointer_focus

    pointer_focus.run(frame, scene, wait, phase, emit)
else:
    phase("idle", lambda: time.sleep(10))
    phase("titles", titles)
    phase("switch", switches)
    phase("lifecycle", lifecycle)
    phase("focus", focus)
validate()
