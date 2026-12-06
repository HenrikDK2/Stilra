"""Drive the session's terminal, launcher, browser and Files app launches."""

import os
import re
import shutil
import subprocess
import tarfile
import time
from contextlib import ExitStack, contextmanager
from pathlib import Path
from tempfile import TemporaryDirectory

from directory_events import CREATE, MOVED_TO, DirectoryEvents
from session_io import log_lines
from visuals import TIMEOUT_SCALE, blur_backdrop, config_edit, deadline, edge_is_blurred, first_map


@contextmanager
def application(desktop, argv, **streams):
    child = subprocess.Popen(argv, env=desktop.env, **streams)

    try:
        yield child
    finally:
        if child.poll() is None:
            child.terminate()

            try:
                child.wait(timeout=5 * TIMEOUT_SCALE)
            except subprocess.TimeoutExpired:
                child.kill()
                child.wait()
                raise

        if child.stdin:
            child.stdin.close()

        if child.stdout:
            child.stdout.close()


def green_output(frame):
    return any(
        green > max(red, blue) + 60
        for y in range(24, frame.height // 2, 4)
        for x in range(80, frame.width // 2, 4)
        for red, green, blue in (frame.pixel(x, y),)
    )


def shell_command(desktop, proof):
    with DirectoryEvents(proof.parent, MOVED_TO) as events:
        desktop.text("journeyproof")
        desktop.key("Return")

        if not proof.exists():
            assert os.fsencode(proof.name) in events.names(timeout=3 * TIMEOUT_SCALE), (
                "terminal command did not run"
            )

    with deadline("typed command ran but green output did not appear"):
        desktop.until_frame(green_output)

    assert proof.read_text().splitlines() == [
        desktop.env["SHELL"],
        "Sunity-cursors",
        "24",
        desktop.env["PATH"],
        "journey-profile",
    ]
    proof.unlink()


def terminal(desktop):
    desktop.step("type a shell command in Alacritty and verify environment and KDE blur")
    config = Path(desktop.env["XDG_CONFIG_HOME"])
    shell = Path(desktop.env["SHELL"]).name
    profile = config / "fish/conf.d/journey.fish" if shell == "fish" else desktop.home / ".profile"
    profile.parent.mkdir(parents=True, exist_ok=True)
    original = profile.read_bytes() if profile.exists() else None
    proof = desktop.home / "terminal-env"
    command = desktop.home / "bin/journeyproof"
    original_command = command.read_bytes()
    command.write_text(
        "#!/bin/sh\n"
        "printenv SHELL XCURSOR_THEME XCURSOR_SIZE PATH JOURNEY_PROFILE"
        ' > "$HOME/terminal-env.tmp"\n'
        'mv "$HOME/terminal-env.tmp" "$HOME/terminal-env"\n'
        'printf "\\033[48;2;8;232;29m    journey output    \\033[0m\\n"\n'
    )
    profile.write_text(
        "set -gx JOURNEY_PROFILE journey-profile\n"
        if shell == "fish"
        else "export JOURNEY_PROFILE=journey-profile\n"
    )

    try:
        with blur_backdrop(desktop):
            started = time.monotonic_ns()
            desktop.key("Super+Return")

            try:
                try:
                    with deadline("Alacritty never mapped after Super+Return"):
                        first_map(desktop, rb'app_id=Some\("(?i:alacritty)"\)', started)
                except AssertionError as error:
                    log = desktop.log.parent / "apps/alacritty.log"

                    if log.is_file():
                        raise AssertionError(f"{error}\n{log.read_text()[-1500:]}") from error

                    raise

                shell_command(desktop, proof)

                with deadline("Alacritty opacity 0.7 did not blur the sharp wallpaper edge"):
                    desktop.until_frame(lambda frame: edge_is_blurred(frame, frame.height // 2, 20))
            finally:
                desktop.key("Super+d")

        desktop.step("spawn two foot shortcuts with different app IDs after a config reload")

        with config_edit(
            desktop,
            lambda text: (
                re.sub(r"(?m)^terminal\s*=.*$", "terminal = foot", text)
                + "\nkeybinds {\n Mod+F8 = spawn foot -a foot-first\n"
                " Mod+F9 = spawn foot -a foot-second\n}\n"
            ),
        ):
            started = time.monotonic_ns()
            desktop.key("Super+Return")

            with deadline("foot never mapped after changing the terminal setting"):
                first_map(desktop, rb'app_id=Some\("foot"\)', started)

            desktop.key("Super+d")
            started = time.monotonic_ns()
            desktop.key("Super+F8")

            try:
                with deadline("foot never mapped after the configured spawn shortcut"):
                    first_map(desktop, rb'app_id=Some\("foot-first"\)', started)

                shell_command(desktop, proof)
            finally:
                desktop.key("Super+d")

            started = time.monotonic_ns()
            desktop.key("Super+F9")

            try:
                with deadline("the second foot shortcut did not keep its own app ID"):
                    first_map(desktop, rb'app_id=Some\("foot-second"\)', started)
            finally:
                desktop.key("Super+d")
    finally:
        command.write_bytes(original_command)
        proof.unlink(missing_ok=True)
        proof.with_suffix(".tmp").unlink(missing_ok=True)

        if original is None:
            profile.unlink(missing_ok=True)
        else:
            profile.write_bytes(original)


def browser(desktop):
    desktop.step("load an offline Firefox page and inspect its pixels")

    with TemporaryDirectory(dir=desktop.home) as directory:
        root = Path(directory)
        page = root / "journey.html"
        page.write_text('<body style="background:#25a041"><h1>Journey</h1></body>')
        profile = root / "profile"
        profile.mkdir()
        preferences = (
            'user_pref("browser.aboutwelcome.enabled", false);\n'
            'user_pref("browser.shell.checkDefaultBrowser", false);\n'
        )

        if desktop.env["WM_VK_RENDER_NODE"] == "0":
            preferences += 'user_pref("gfx.webrender.software", true);\n'

        (profile / "user.js").write_text(preferences)
        started = time.monotonic_ns()

        args = [
            "firefox",
            "--offline",
            "--no-remote",
            "--kiosk",
            "--profile",
            profile,
            page.as_uri(),
        ]

        with application(desktop, args):
            with deadline("Firefox never mapped its local page", seconds=12):
                first_map(desktop, rb'app_id=Some\("[^"]*(?i:firefox)[^"]*"\)', started)

            observed = []

            def page_visible(frame):
                pixel = frame.pixel(405, 405)

                if not observed or pixel != observed[-1]:
                    observed.append(pixel)

                return pixel == (37, 160, 65)

            try:
                with deadline(
                    "Firefox mapped but content stayed black or missed the page color", 8
                ):
                    desktop.until_frame(page_visible)
            except AssertionError as error:
                raise AssertionError(f"{error}. Recent page pixels: {observed[-8:]}") from error


def dmabuf_rgba(desktop):
    fixture = Path(shutil.which("wm", path=desktop.env["PATH"])).parent / "examples/flow-client"
    buffers = []

    if Path("/dev/udmabuf").exists():
        buffers.append(("dma-rgba", (0, 0, 255)))
    else:
        print("dmabuf-rgba LINEAR skipped: no /dev/udmabuf", flush=True)

    if desktop.env["WM_VK_RENDER_NODE"] != "0":
        buffers.append(("dma-gpu-rgba", (255, 0, 0)))

    for mode, color in buffers:
        desktop.step(f"map {mode} and verify the AB24 pixel channels")
        started = time.monotonic_ns()

        argv = ["env", "VK_LOADER_LAYERS_DISABLE=*", fixture, "1", mode, mode]

        with application(desktop, argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE) as child:
            if mode == "dma-gpu-rgba":
                with deadline("GPU fixture did not report its AB24 modifier"):
                    report = child.stdout.readline().strip()

                if report == b"gpu skip":
                    print("dmabuf-rgba GPU skipped: no exportable AB24 modifier", flush=True)
                    continue

                assert report.startswith(b"gpu planes "), report
                print(f"dmabuf-rgba {report.decode()}", flush=True)

            with deadline(f"{mode} did not map"):
                first_map(desktop, rb'app_id=Some\("' + mode.encode() + rb'"\)', started)

            with deadline(f"{mode} did not draw the expected color"):
                desktop.region((100, 100, 1, 1), lambda area: area.pixel(0, 0) == color)


def launcher(desktop):
    with blur_backdrop(desktop):
        area = (710, 310, 500, 380)
        baseline = desktop.until_frame(lambda _: True).crop(*area)

        def contents(frame):
            return frame.crop(*area).max_difference(baseline) > 60 and any(
                edge_is_blurred(frame, y, 4)
                for y in range(frame.height // 4, frame.height * 3 // 4, 8)
            )

        for action in ("open", "reopen"):
            desktop.step(f"{action} LookApp and inspect content over blurred wallpaper")
            started = time.monotonic_ns()
            desktop.key("Super+space")

            with deadline("LookApp never mapped after Super+Space"):
                first_map(desktop, rb'namespace="lookapp"', started)

            try:
                with deadline("LookApp mapped without visible content over blurred wallpaper"):
                    desktop.until_frame(contents)
            finally:
                desktop.key("Super+space")

            with deadline("Super+Space did not dismiss LookApp"):
                desktop.golden(area, baseline, tolerance=2)

        desktop.step("verify the ext blur region when a launcher requests both blur protocols")
        # The pinned headless LookApp does not reproduce the live client's KDE request.
        fixture = Path(shutil.which("wm", path=desktop.env["PATH"])).parent / "examples/flow-client"
        argv = [fixture, "dual-blur"]

        with application(desktop, argv, stdin=subprocess.PIPE, stderr=subprocess.PIPE) as child:
            with child.stderr, deadline("dual-protocol blur client lost its connection"):
                assert b"blur ready\n" in child.stderr, "dual-protocol blur never committed"

            with deadline("KDE request replaced the ext blur region"):
                desktop.until_frame(lambda frame: edge_is_blurred(frame, 120, 4))


def application_logs(desktop):
    desktop.step("open a MIME handler from Files and close Files before the handler writes stderr")

    with TemporaryDirectory(dir=desktop.home) as directory:
        root = Path(directory)
        folder = root / "folder"
        folder.mkdir()
        (folder / "test.journey-log").touch()
        data = Path(desktop.env["XDG_DATA_HOME"])
        entry = data / "applications/journey-stderr.desktop"
        mime = data / "mime/globs2"
        mime.parent.mkdir(exist_ok=True)
        original_mime = mime.read_bytes() if mime.exists() else None
        associations = Path(desktop.env["XDG_CONFIG_HOME"]) / "mimeapps.list"
        original_associations = associations.read_bytes() if associations.exists() else None
        gate = root / "write-stderr"
        marker = b"journey stderr after Files exited"
        writer = root / "journey-stderr"
        app_log = desktop.log.parent / "apps/journey-stderr.log"
        os.mkfifo(gate)
        writer.write_text(f'#!/bin/sh\nread -r line < "{gate}"\nprintf "%s\\n" "$line" >&2\n')
        writer.chmod(0o700)
        entry.write_text(
            f"[Desktop Entry]\nType=Application\nName=Journey stderr\nExec={writer} %f\n"
            "MimeType=application/x-journey-stderr;\n"
        )
        globs = b"100:application/x-journey-stderr:*.journey-log\n"
        mime.write_bytes((original_mime or b"") + globs)
        associations.write_bytes(
            (original_associations or b"") + b"\n[Default Applications]\n"
            b"application/x-journey-stderr=journey-stderr.desktop;\n"
        )

        try:
            started = time.monotonic_ns()

            with application(desktop, ["files", folder]) as files:
                with deadline("Files did not open the fixture directory"):
                    first_map(desktop, rb'app_id=Some\("files"\)', started)

                with DirectoryEvents(app_log.parent, CREATE) as events:
                    desktop.key("Down", "Return")

                    if not app_log.exists():
                        assert os.fsencode(app_log.name) in events.names(timeout=4), (
                            "Files did not launch handler"
                        )

                desktop.key("Ctrl+w")
                assert files.wait(timeout=4) == 0, "Files did not exit cleanly"

            with deadline("handler did not write stderr after Files exited"), ExitStack() as stack:
                with gate.open("wb") as stream:
                    stream.write(marker + b"\n")

                assert marker + b"\n" in log_lines(app_log, stack)

            desktop.step("read problem summary and inspect the support bundle")
            cli = Path(__file__).resolve().parents[1] / "dev/stilra-logs"
            problems = desktop.run("bash", cli, "--problems")
            assert re.search(rb"Renderer software|Renderer vulkan", problems), problems
            assert b"level=Error" not in problems, problems
            bundle = root / "support.tar.gz"
            desktop.run("bash", cli, "--bundle", bundle)

            with tarfile.open(bundle) as archive:
                assert marker in archive.extractfile("./apps/journey-stderr.log").read()
        finally:
            entry.unlink()
            app_log.unlink(missing_ok=True)

            if original_mime is None:
                mime.unlink()
            else:
                mime.write_bytes(original_mime)

            if original_associations is None:
                associations.unlink()
            else:
                associations.write_bytes(original_associations)
