"""Measure opening and idle costs for real shell glass in a private desktop."""

import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import shutil
import signal
from statistics import median
import subprocess
import sys
from tempfile import TemporaryDirectory
import time

from jeepney import DBusAddress, new_method_return
from jeepney.bus_messages import message_bus
from jeepney.io.blocking import open_dbus_connection

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "journey"))

import host
import network_secrets as nm
from panel_cases import notify
from polkit_cases import call_from
from visuals import frost_backdrop


def bench(renderer, side, binaries):
    with TemporaryDirectory(prefix="stilra-frost-bench-") as directory:
        work = Path(directory)
        root = work / "desktop"
        root.mkdir()
        wrapped = work / "bin"
        wrapped.mkdir()

        for path in binaries.iterdir():
            if path.name not in {"stilra-session", "wm"}:
                (wrapped / path.name).symlink_to(path)

        shutil.copy2(binaries / "stilra-session", wrapped)
        wm = wrapped / "wm"
        wm.write_text(
            "#!/bin/sh\nexport WM_BENCH_COMPOSE=1 WM_BENCH_COMPOSE_STAGES=1\n"
            + f'exec "{binaries / "wm"}" --trace "{work / "trace"}" "$@"\n'
        )
        wm.chmod(0o700)

        def environment(*args, **kwargs):
            env = original_environment(*args, **kwargs)
            env.update(
                STILRA_HEADLESS_SIZE="5120x1440",
                WM_BENCH_SIZE="5120x1440",
            )

            with (root / "config/stilra/config").open("a") as source:
                source.write(f"\ntheme {{\n frost = {side}\n}}\n")

            return env

        intervals = {}
        wakes = {}

        def run(desktop):
            selected = next(
                row
                for row in desktop.log.read_text().splitlines()
                if 'component=wm category=startup session="wayland-stilra-' in row
            )
            pid = int(selected.split(" pid=", 1)[1].split()[0])

            def schedules():
                return int(Path(f"/proc/{pid}/schedstat").read_text().split()[2])

            def measure(name, bounds, old, trigger):
                start = time.monotonic_ns()
                frame = desktop.until_frame(
                    lambda frame: frame.crop(*bounds).max_difference(old) > 20, trigger=trigger
                )
                intervals[name] = (start, time.monotonic_ns())

                return frame

            def opens(name, backdrop, bounds, trigger, close=None):
                old = backdrop.crop(*bounds)
                frame = measure(name, bounds, old, trigger)
                # The frame capture completes after composition. Let its callback tail settle.
                time.sleep(0.10)
                count = schedules()
                start = time.monotonic_ns()
                time.sleep(0.30)
                wakes[name] = schedules() - count
                intervals[name + "_idle"] = (start, time.monotonic_ns())

                if close:
                    close()
                    desktop.golden(bounds, old, tolerance=2)

                return frame

            with frost_backdrop(desktop) as backdrop:
                assert (backdrop.width, backdrop.height) == (5120, 1440)
                opens(
                    "calendar",
                    backdrop,
                    (96, 1140, 330, 260),
                    lambda: desktop.key("Super+n"),
                    lambda: desktop.key("Escape"),
                )

                with closing(open_dbus_connection(desktop.env["DBUS_SESSION_BUS_ADDRESS"])) as c:
                    opens("toast", backdrop, (backdrop.width - 300, 10, 290, 75), lambda: notify(c))

                address = f"unix:path={root}/private-nm"
                bus = host.child(
                    desktop.stack,
                    [
                        "dbus-daemon",
                        f"--config-file={root}/bus.conf",
                        "--nofork",
                        "--print-address=1",
                        f"--address={address}",
                    ],
                    desktop.env,
                )
                assert bus.stdout.readline().startswith(address.encode())
                env = desktop.env | {
                    "DBUS_SYSTEM_BUS_ADDRESS": address,
                    "DBUS_SESSION_BUS_ADDRESS": address,
                    "STILRA_OPENVPN_AUTH_DIALOG": os.environ["STILRA_OPENVPN_AUTH_DIALOG"],
                }

                with closing(open_dbus_connection(address)) as c:
                    for name in (nm.NM, nm.KEYRING):
                        assert c.send_and_get_reply(message_bus.RequestName(name, 4)).body == (1,)

                    with subprocess.Popen(
                        ["stilra-polkit", "--watch-parent", "--network"],
                        env=env,
                        stdin=subprocess.PIPE,
                    ) as agent:
                        try:
                            register = call_from(c, "RegisterWithCapabilities")
                            c.send(new_method_return(register))
                            destination = DBusAddress(
                                "/org/freedesktop/NetworkManager/SecretAgent",
                                register.header.fields[nm.HeaderFields.sender],
                                nm.AGENT,
                            )

                            def prompt():
                                serial = nm.get(
                                    c,
                                    destination,
                                    "stored",
                                    5,
                                    hints=(
                                        "x-vpn-message:Enter your one-time code",
                                        "x-dynamic-challenge:challenge-response",
                                    ),
                                    openvpn=True,
                                )
                                nm.stored_password(c, serial)

                            bounds = (2330, 625, 460, 190)
                            frame = opens("nm", backdrop, bounds, prompt)
                            measure(
                                "nm_edit", bounds, frame.crop(*bounds), lambda: desktop.text("7")
                            )
                            desktop.key("Escape")
                            desktop.golden(bounds, backdrop.crop(*bounds), tolerance=2)
                        finally:
                            agent.stdin.close()
                            assert agent.wait(timeout=10) == 0

        host.CASES["shell-cost"] = run
        host.environment = environment
        host.run(root, wrapped, renderer, ["shell-cost"])
        trace = []

        for row in (work / "trace").read_text().splitlines():
            fields = row.split()
            trace.append((int(fields[0]), fields[1], fields[2:]))

        event = "compose-ns" if renderer == "software" else "gpu-compose-ns"
        blur = "blur-ns" if renderer == "software" else "gpu-compose-stages"
        result = {}

        for label, (start, end) in intervals.items():
            rows = [(kind, values) for timestamp, kind, values in trace if start <= timestamp < end]
            compose = [int(values[0]) for kind, values in rows if kind == event]

            if renderer == "software":
                passes = [int(values[0]) for kind, values in rows if kind == blur]
            else:
                stages = [
                    dict(field.split("=") for field in values)
                    for kind, values in rows
                    if kind == blur
                ]
                passes = [int(stage["blur_ns"]) for stage in stages if int(stage["blur_rects"])]

            if not label.endswith("_idle"):
                assert compose, (renderer, side, label)

            result[label] = [
                len(compose),
                sum(compose),
                sum(passes),
                wakes.get(label.removesuffix("_idle")),
            ]

        return result


original_environment = host.environment
parser = argparse.ArgumentParser()
parser.add_argument("binaries", type=Path)
parser.add_argument("--pairs", type=int, default=8)
parser.add_argument("--renderer", choices=["software", "vulkan"], action="append")
args = parser.parse_args()
signal.signal(signal.SIGALRM, host.timeout)

for renderer in args.renderer or ("software", "vulkan"):
    pairs = []
    for pair in range(args.pairs):
        samples = {}
        for side in ("off", "on") if pair % 2 == 0 else ("on", "off"):
            signal.alarm(90)
            samples[side] = bench(renderer, side, args.binaries.resolve())
            print("FROST_SAMPLE", renderer, pair + 1, side, json.dumps(samples[side]), flush=True)
            signal.alarm(0)
        pairs.append(samples)
    for label in pairs[0]["on"]:
        off = median(pair["off"][label][1] for pair in pairs)
        on = median(pair["on"][label][1] for pair in pairs)
        delta = median(pair["on"][label][1] - pair["off"][label][1] for pair in pairs)
        print("FROST_SUMMARY", renderer, label, off, on, delta, flush=True)
