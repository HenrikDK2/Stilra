"""Drive the real greeter and session on a private headless display."""

import faulthandler
import os
import resource
import signal
import sys
import tempfile
import time
from contextlib import ExitStack
from pathlib import Path

from desktop import CASES, Desktop, logout
import captures
import chromium_rgba
import config_reload
import metrics
import panel_resources
from frame_prune import pruning
from drag_cadence import check_drag_cadence
from callback_probe import verify_pacing
from greeter_cases import child, greeter, login
import profile_services
import vclock
from log_guard import LogGuard, inspect_diagnostics
from lock_policy import write_helper
import output_variants
from pulse_case import dashboard_audio
from session_env import (
    PANEL_CASES,
    assert_activation_lifecycle,
    environment,
    prepare_x11_activation,
    reject_foreign_activation,
)
from shell_cases import SIMULATED_DEVICE_LOSS
from sharing import DAEMON_WARNINGS, prepare, start_audio_video, start_buses, start_frontend
from visuals import TIMEOUT_SCALE, first_map


def run(
    root,
    binaries,
    renderer,
    cases,
    output_size=None,
    lavapipe=False,
    hdr=False,
    *,
    shot=None,
    scale=None,
):
    setup = vclock.REAL_S()
    file_chooser = "file-chooser" in cases
    uses_portal = bool({"file-chooser", "portal", "webrtc-share", *PANEL_CASES}.intersection(cases))

    with ExitStack() as stack:
        # At 1.2, the lock's logical buffer resamples to the exact output dimensions.
        scale = scale or ("1.2" if "lock" in cases else "1.15")
        os.environ[captures.SCALE] = scale
        env = (
            shot.environment(root, binaries, renderer, cases)
            if shot
            else environment(root, binaries, renderer, scale=scale, cases=cases, lavapipe=lavapipe)
        )

        if threads := os.environ.get("LP_NUM_THREADS"):
            env["LP_NUM_THREADS"] = threads

        if "terminal" in cases:
            env["WM_TEST_PROFILE_STALL_NS"] = "250000000"

        if "webrtc-share" in cases:
            env["WM_TEST_PANEL_CLOCK_ON_PRESS"] = "1"

        if PANEL_CASES.intersection(cases) and shot is None:
            panel_resources.prepare(root, env)

        chromium = output_size and cases == ["dmabuf-rgba"]

        if {"windows", "dock-peek"}.intersection(cases):
            del env["WM_TEST_ANIMATIONS"]
            env["XKB_DEFAULT_LAYOUT"] = "dk"

        if output_size:
            env.update(STILRA_HEADLESS_SIZE=output_size, WM_BENCH_SIZE=output_size)

            if cases == ["launcher"]:
                env["WM_SEEK_PLACEMENT_ONLY"] = "1"

        chromium_rgba.configure_output(env, hdr=hdr)

        if chromium or (output_size and renderer == "vulkan" and env["WM_VK_RENDER_NODE"] != "0"):
            env["WM_TEST_ANIMATION_FRAMES_PAUSE"] = str(root / "frames.pause")

        if output_size and renderer == "vulkan" and env["WM_VK_RENDER_NODE"] != "0":
            env.update(
                WM_BENCH_COMPOSE="1",
                WM_BENCH_COMPOSE_STAGES="1",
                WM_TEST_KMS_TRACE=str(root / "trace"),
            )

            if {"window-move-trails", "window-handle-damage"} & set(cases):
                env["WM_TEST_IMAGE_AUDIT"] = str(root / "image-audit")

        if vclock.enabled(cases, env) and shot is None:
            vclock.start(stack, root, env, child)

        logs = stack.enter_context(
            LogGuard(Path(env["XDG_STATE_HOME"]) / "stilra/logs", daemon_warnings=DAEMON_WARNINGS)
        )

        if "lock" in cases:
            (logs.directories[0] / "wm.log.1").write_text(
                "wall=1.000000000 mono_ns=1 pid=1 level=Warn component=wm "
                "category=config msg=old session config warning\n"
            )

            # The idle lock is the lock beside the compositor, never a PATH shim, so it
            # reaches the PAM fixture through the session environment.
            env["LOCK_HELPER"] = str(write_helper(Path(env["HOME"])))

        if "lock" in cases or "device-loss-foreign" in cases:
            if renderer == "vulkan":
                env["WM_TEST_DEVICE_LOST"] = f"submit:{root / 'lose-vulkan'}"

        prepare(root, env, files=binaries if file_chooser else None)
        profile_portal = profile_services.prepare(root, env, cases)

        if "greeter-login" in cases:
            logs.begin("reject Stilra activation in a KDE environment")
            reject_foreign_activation(root, binaries, env)
            prepare_x11_activation(root)

        if "wallpaper" in cases:
            env["STILRA_HEADLESS_OUTPUTS"] = "2"
            config = Path(env["XDG_CONFIG_HOME"]) / "stilra/config"

            with config.open("a") as source:
                source.write(
                    "\noutput WM-2 {\n enabled = no\n mode = 960x1080@60\n scale = 1.5\n}\n"
                )

        start_buses(stack, root, env, chooser=file_chooser)

        if uses_portal:
            start_audio_video(stack, env, child)

        fixtures = binaries / "examples/panel-fixtures"
        power_fixture = "power:100" if PANEL_CASES.intersection(cases) and shot is None else "power"
        # A sparse rail (few indicators) keeps the stacked two-line clock.
        sparse = "WM_TEST_PANEL_SPARSE" in env
        names = ["power"] if sparse else ["nm", "bluez", power_fixture, "mpris"]
        expected = [b"power", b"power"]

        if not sparse:
            expected = [b"bluez", b"mpris", b"nm", *expected]

        peers = child(stack, [fixtures, *names], env)
        ready = []

        for row in peers.stdout:
            if row.startswith(b"ready "):
                ready.append(row.strip().split()[1])

            if sorted(ready) == expected:
                break

        audio = dashboard_audio(stack, env, cases, device_list=shot is None)
        frames = root / "frames"
        frames.mkdir()
        stack.enter_context(pruning(frames))
        frame_environment = {
            "WM_TEST_ANIMATION_FRAMES": str(frames),
            "WM_TEST_FRAMES_CURSOR": str(root / "frames.cursor"),
        }
        session_stderr = config_reload.prepare_login(stack, binaries, env, renderer, cases, shot)

        startup_ns = time.monotonic_ns()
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

        desktop = Desktop(env, stack, logs)

        if uses_portal:
            desktop.portal_frontend = start_frontend(
                stack, env, child, activate=profile_portal, chooser=file_chooser
            )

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
        PHASES["setup"] = vclock.REAL_S() - setup
        print(f"{renderer} {' '.join(cases)} setup {PHASES['setup']:.2f}s", flush=True)

        if shot:
            return shot.capture(desktop)

        for case in cases:
            started = vclock.REAL_S()
            logs.begin(case)

            try:
                if chromium:
                    chromium_window = chromium_rgba.run(desktop, hdr=hdr)
                else:
                    CASES[case](desktop)
            except Exception as error:
                error.add_note(f"{renderer} {case}: {logs.step}")

                for path in sorted(desktop.log.parent.glob("apps/*.log")):
                    if contents := path.read_text(errors="replace").strip():
                        error.add_note(f"{path.name}:\n{contents[-1500:]}")

                raise
            finally:
                PHASES["case"] += vclock.REAL_S() - started
                print(f"{renderer} {case} {vclock.REAL_S() - started:.2f}s", flush=True)

        files = None

        if "lock" in cases:
            logs.begin("open Files before logout")
            started = time.monotonic_ns()
            files = child(stack, ["files", root], env)
            first_map(desktop, rb'app_id=Some\("files"\)', started)

        logs.begin("log out")

        if capture is not None:
            capture.finish()
            profile_services.verify(capture, cases, startup_ns)

        logout(desktop, root, power_menu="osd-power" in cases)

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
                chromium_rgba.check_trace(logs, trace, chromium_window, hdr)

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
            verify_pacing((root / "trace").read_text(), desktop.callback_pacing)

        assert_activation_lifecycle(root)
        logs.begin("return to greeter")
        greeter(stack, env, renderer, child)
        logs.begin("inspect and bundle diagnostics")
        inspect_diagnostics(root, env)


# Wall seconds per run phase; the suite stores them in journey-durations.json.
PHASES = {"setup": 0.0, "case": 0.0}


def timeout(*_):
    raise TimeoutError("journey event deadline expired")


def worker(binaries, renderer, case, *options):
    signal.signal(signal.SIGALRM, timeout)
    # Backstop for a hang SIGALRM cannot interrupt (blocked in a C call or a child):
    # dump every thread's stack to stderr, which the suite reports, then exit.
    faulthandler.dump_traceback_later(90 * TIMEOUT_SCALE + 30, exit=True)
    scale = captures.configure(binaries, renderer, case, options)
    metrics.configure(binaries, case, options)
    vclock.configure(options)

    started = vclock.REAL_S()

    try:
        with tempfile.TemporaryDirectory(prefix="stilra-journey-") as home, captures.on_failure():
            signal.alarm(90 * TIMEOUT_SCALE)
            run(
                Path(home),
                binaries,
                renderer,
                [case],
                output_variants.size(options),
                lavapipe="--lavapipe" in options,
                hdr="--hdr" in options,
                scale=scale,
            )
            signal.alarm(0)
    finally:
        # Teardown is everything after the cases: logout, greeter return, diagnostics, cleanup.
        total = vclock.REAL_S() - started
        teardown = max(0.0, total - PHASES["setup"] - PHASES["case"])
        # The driver plus every process it waited for; daemons reaped by the sandbox's
        # pid 1 are not counted, so this is a floor of the desktop's CPU time.
        cpu = sum(
            usage.ru_utime + usage.ru_stime
            for usage in map(resource.getrusage, (resource.RUSAGE_SELF, resource.RUSAGE_CHILDREN))
        )
        print(
            f"journey-phases setup={PHASES['setup']:.2f} case={PHASES['case']:.2f} "
            f"teardown={teardown:.2f} cpu={cpu:.1f}",
            flush=True,
        )


if __name__ == "__main__":
    if sys.argv[1] == "--worker":
        worker(Path(sys.argv[2]).resolve(), *sys.argv[3:])
    else:
        from suite import suite

        sys.exit(suite(Path(sys.argv[1]).resolve(), sys.argv[2:]))
