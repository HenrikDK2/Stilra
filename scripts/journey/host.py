"""Drive the real greeter and session on a private headless display."""

import os
import signal
import subprocess
import sys
import tempfile
import time
from contextlib import ExitStack, closing
from pathlib import Path

from desktop import CASES, Desktop
from chromium_rgba import check_chromium_cadence, chromium_rgba, chromium_variants
from drag_cadence import check_drag_cadence
from failure_report import report
from greeter_cases import child, greeter, login
from input_devices import Fake
from log_guard import LogGuard
from pulse_case import pulse
from session_env import environment, reject_foreign_activation
from shell_cases import SIMULATED_DEVICE_LOSS
from sharing import DAEMON_WARNINGS, prepare, start_audio_video, start_buses, start_frontend
from visuals import TIMEOUT_SCALE, first_map


def run(root, binaries, renderer, cases, output_size=None, lavapipe=False):
    setup = time.monotonic()
    uses_portal = bool({"panel-dashboard", "portal", "webrtc-share"}.intersection(cases))

    with ExitStack() as stack:
        # At 1.2, the lock's logical buffer resamples to the exact output dimensions.
        scale = "1.2" if "lock" in cases else "1.15"
        env = environment(root, binaries, renderer, scale=scale, cases=cases, lavapipe=lavapipe)

        if "terminal" in cases:
            env["WM_TEST_PROFILE_STALL_NS"] = "250000000"

        if "webrtc-share" in cases:
            env["WM_TEST_PANEL_CLOCK_ON_PRESS"] = "1"

        chromium = output_size and cases == ["dmabuf-rgba"]

        if "windows" in cases:
            del env["WM_TEST_ANIMATIONS"]
            env["XKB_DEFAULT_LAYOUT"] = "dk"

        if output_size:
            env.update(STILRA_HEADLESS_SIZE=output_size, WM_BENCH_SIZE=output_size)

        if chromium or (output_size and renderer == "vulkan" and env["WM_VK_RENDER_NODE"] != "0"):
            env["WM_TEST_ANIMATION_FRAMES_PAUSE"] = str(root / "frames.pause")

        if output_size and renderer == "vulkan" and env["WM_VK_RENDER_NODE"] != "0":
            env.update(
                WM_BENCH_COMPOSE="1",
                WM_BENCH_COMPOSE_STAGES="1",
                WM_TEST_KMS_TRACE=str(root / "trace"),
            )

        logs = stack.enter_context(
            LogGuard(Path(env["XDG_STATE_HOME"]) / "stilra/logs", daemon_warnings=DAEMON_WARNINGS)
        )

        if "lock" in cases:
            (logs.directories[0] / "wm.log.1").write_text(
                "wall=1.000000000 mono_ns=1 pid=1 level=Warn component=wm "
                "category=config msg=old session config warning\n"
            )

            if renderer == "vulkan":
                env["WM_TEST_DEVICE_LOST"] = f"submit:{root / 'lose-vulkan'}"

        prepare(root, env)

        if "greeter-login" in cases:
            logs.begin("reject Stilra activation in a KDE environment")
            reject_foreign_activation(root, binaries, env)

        if "wallpaper" in cases:
            env["STILRA_HEADLESS_OUTPUTS"] = "2"
            config = Path(env["XDG_CONFIG_HOME"]) / "stilra/config"

            with config.open("a") as source:
                source.write(
                    "\noutput WM-2 {\n enabled = no\n mode = 960x1080@60\n scale = 1.5\n}\n"
                )

        start_buses(stack, root, env)

        if uses_portal:
            start_audio_video(stack, env, child)

        fixtures = binaries / "examples/panel-fixtures"
        peers = child(stack, [fixtures, "nm", "bluez", "power", "mpris"], env)
        ready = []

        for row in peers.stdout:
            if row.startswith(b"ready "):
                ready.append(row.strip().split()[1])

            if sorted(ready) == [b"bluez", b"mpris", b"nm", b"power", b"power"]:
                break

        audio = stack.enter_context(pulse(env)) if "panel-dashboard" in cases else None
        frames = root / "frames"
        frames.mkdir()
        frame_environment = {"WM_TEST_ANIMATION_FRAMES": str(frames)}
        session_stderr = None

        if "greeter-login" in cases:
            session_stderr = stack.enter_context((root / "session.stderr").open("wb"))

        session = login(
            root, stack, env, renderer, session_env=frame_environment, stderr=session_stderr
        )
        env.update(frame_environment)
        display = session.stdout.readline().decode().strip()
        assert display == f"wayland-stilra-{session.pid}", display
        env["WAYLAND_DISPLAY"] = display
        env["STILRA_SESSION"] = "1"
        capture = None

        if "WM_PROFILE" in env:
            from stilra_profile.sandbox import Capture

            variant = f"-{output_size}" if output_size else ""
            capture = Capture(env, label=f"{renderer}-{'-'.join(cases)}{variant}")
            stack.callback(capture.finish)

        if uses_portal:
            start_frontend(stack, env, child)

        desktop = Desktop(env, stack, logs)
        desktop.audio = audio
        desktop.panel_peers = peers
        desktop.mapped(b'namespace="panel"')

        if "WM_TEST_KMS_TRACE" in env:
            startup = next(
                row
                for row in desktop.log.read_text().splitlines()
                if f'component=wm category=startup session="{display}" ' in row
            )
            desktop.compositor_pid = int(startup.split(" pid=", 1)[1].split()[0])

        selection = f'category=renderer renderer="{renderer}" backend="headless"'
        selected = next(row for row in desktop.log.read_text().splitlines() if selection in row)
        print(selected.split("category=renderer ", 1)[1], flush=True)
        print(f"{renderer} {' '.join(cases)} setup {time.monotonic() - setup:.2f}s", flush=True)

        for case in cases:
            started = time.monotonic()
            logs.begin(case)

            try:
                if chromium:
                    chromium_window = chromium_rgba(desktop, dmabuf="WM_TEST_KMS_TRACE" in env)
                else:
                    CASES[case](desktop)
            except Exception as error:
                error.add_note(f"{renderer} {case}: {logs.step}")

                for path in sorted(desktop.log.parent.glob("apps/*.log")):
                    if contents := path.read_text(errors="replace").strip():
                        error.add_note(f"{path.name}:\n{contents[-1500:]}")

                raise
            finally:
                print(f"{renderer} {case} {time.monotonic() - started:.2f}s", flush=True)

        files = None

        if "lock" in cases:
            logs.begin("open Files before logout")
            started = time.monotonic_ns()
            files = child(stack, ["files", root], env)
            first_map(desktop, rb'app_id=Some\("files"\)', started)

        logs.begin("log out")

        if capture is not None:
            capture.finish()

        # The compositor can close the device as soon as the logout binding fires.
        with closing(Fake(root / "keyboard")) as keyboard:
            keyboard.send(
                2_000_000, (1, 125, 1), (1, 42, 1), (1, 18, 1), (1, 18, 0), (1, 42, 0), (1, 125, 0)
            )

        assert session.wait() == 0

        if "WM_BENCH_COMPOSE_STAGES" in env:
            logs.begin("check Vulkan compose timings after the wide window interactions")
            trace = (root / "trace").read_text().splitlines()
            timings = [
                dict(field.split("=") for field in row.split()[2:])
                for row in trace
                if " gpu-compose-stages " in row
            ]
            assert timings, "missing Vulkan compose stage timings"

            for stages in timings:
                assert stages.keys() == {
                    "upload_ns",
                    "blur_ns",
                    "draw_ns",
                    "submit_ns",
                    "fence_export_ns",
                    "wait_ns",
                    "blur_rects",
                }, stages
                assert int(stages["submit_ns"]) > 0, stages

            if chromium:
                logs.begin("check Chromium dma-buf animation cadence and upload budget")
                check_chromium_cadence(trace, chromium_window)

        if files is not None:
            assert files.wait() == 0
            logs.begin("check logout diagnostics")
            cli = Path(__file__).resolve().parents[1] / "dev/stilra-logs"
            problems = desktop.run("bash", cli, "--problems")
            assert problems.startswith(f"Session {display} |".encode()), problems
            assert not [
                row
                for row in problems.splitlines()
                if (b"level=Warn" in row or b"level=Error" in row)
                and not (
                    renderer == "vulkan"
                    and b"level=Warn component=wm category=renderer " in row
                    and row.endswith(f"msg={SIMULATED_DEVICE_LOSS}".encode())
                )
            ], problems

        if "WM_TEST_KMS_TRACE" in env and "windows" in cases:
            check_drag_cadence(desktop)

        calls = [row.split() for row in (root / "activation").read_text().splitlines()]
        imported = calls[0][2:]
        expected = {"SHELL", "PATH", "WAYLAND_DISPLAY", "XCURSOR_THEME", "STILRA_SESSION"}
        assert expected <= set(imported)
        assert calls == [
            ["dbus-update-activation-environment", "--systemd", *imported],
            ["systemctl", "--user", "start", "stilra-session.target"],
            ["systemctl", "--user", "stop", "stilra-session.target", "graphical-session.target"],
            ["dbus-update-activation-environment", *(key + "=" for key in imported)],
            ["systemctl", "--user", "unset-environment", *imported],
        ]
        logs.begin("return to greeter")
        greeter(stack, env, renderer, child)
        logs.begin("inspect and bundle diagnostics")
        logs_cli = Path(__file__).resolve().parents[1] / "dev/stilra-logs"
        subprocess.run(["bash", logs_cli, "--bundle", root / "logs.tar.gz"], check=True, env=env)
        assert (root / "logs.tar.gz").stat().st_size > 0
        problems = subprocess.check_output(
            [
                "bash",
                Path(__file__).resolve().parents[1] / "dev/stilra-logs",
                "--problems",
                "--level",
                "error",
            ],
            env=env,
            text=True,
        )
        assert "level=Error" not in problems, problems


def timeout(*_):
    raise TimeoutError("journey event deadline expired")


def worker(binaries, renderer, case, *options):
    signal.signal(signal.SIGALRM, timeout)

    with tempfile.TemporaryDirectory(prefix="stilra-journey-") as home:
        signal.alarm(90 * TIMEOUT_SCALE)
        sizes = {"--wide": "5120x1440", "--fractional-resize": "1920x1080"}
        output_size = next((sizes[option] for option in options if option in sizes), None)
        run(Path(home), binaries, renderer, [case], output_size, lavapipe="--lavapipe" in options)
        signal.alarm(0)


def suite(binaries, cases):
    from concurrent.futures import ThreadPoolExecutor

    cases = cases or list(CASES)

    if missing := set(cases) - CASES.keys():
        sys.exit(f"unknown journey cases: {sorted(missing)}")

    renderers = os.environ.get("JOURNEY_RENDERERS", "software,vulkan").split(",")

    if set(renderers) - {"software", "vulkan"}:
        sys.exit(f"unknown renderers: {renderers}")

    if "logs" in cases:
        # A writable mount of the target would expose this pretend host log directory.
        target = Path(__file__).resolve().parents[2] / ".target"
        target.mkdir(exist_ok=True)

        with tempfile.TemporaryDirectory(dir=target) as host_logs:
            marker = Path(host_logs) / "wm.log"
            sandbox_marker = Path("/workspace/.target") / marker.relative_to(target)
            result = subprocess.run(
                ["scripts/dev/sandbox", "/bin/sh", "-ec", 'touch "$1"', "sh", sandbox_marker],
                env=dict(os.environ, STILRA_LOG_DIR=host_logs),
                capture_output=True,
            )
            assert result.returncode == 1, result
            assert b"sandbox build output overlaps host state:" in result.stderr, result.stderr
            assert not marker.exists(), marker

    def isolate(case, renderer, *options):
        argv = [
            "scripts/dev/sandbox",
            sys.executable,
            __file__,
            "--worker",
            binaries,
            renderer,
            case,
            *options,
        ]

        # A passing run prints nothing: setup and timing lines only matter beside a failure.
        with tempfile.TemporaryFile() as logs, tempfile.TemporaryFile() as progress:
            started = time.monotonic()
            result = subprocess.run(argv, stdout=progress, stderr=logs)
            elapsed = time.monotonic() - started
            variant = f" {options[0][2:]}" if options else ""

            if result.returncode:
                progress.seek(0)
                logs.seek(0)
                report(renderer, case + variant, result.returncode, progress.read(), logs.read())
            elif TIMEOUT_SCALE > 1:
                print(f"{renderer} {case}{variant} passed in {elapsed:.1f} s", flush=True)

            return result.returncode, renderer, case, elapsed

    started = time.monotonic()

    with ThreadPoolExecutor(max_workers=int(os.environ.get("JOURNEY_WORKERS", "2"))) as pool:
        jobs = [pool.submit(isolate, case, renderer) for case in cases for renderer in renderers]

        if "windows" in cases:
            jobs.extend(
                pool.submit(isolate, "windows", renderer, "--wide")
                for renderer in renderers
                if renderer != "vulkan"
            )

        if "dmabuf-rgba" in cases:
            jobs.extend(
                pool.submit(isolate, "dmabuf-rgba", *variant)
                for variant in chromium_variants(renderers)
            )

        runs = [job.result() for job in jobs]

    # Keep other journeys off this worker's CPUs and GPU during the cadence gate.
    if "windows" in cases and "vulkan" in renderers:
        runs.append(isolate("windows", "vulkan", "--wide"))

    failed = any(status for status, *_ in runs)

    if not failed:
        _, renderer, case, slowest = max(runs, key=lambda run: run[3])
        print(
            f"journey ok: {len(runs)} runs in {time.monotonic() - started:.1f} s, "
            f"slowest {renderer} {case} {slowest:.1f} s"
        )

    return int(failed)


if __name__ == "__main__":
    if sys.argv[1] == "--worker":
        worker(Path(sys.argv[2]).resolve(), *sys.argv[3:])
    else:
        sys.exit(suite(Path(sys.argv[1]).resolve(), sys.argv[2:]))
