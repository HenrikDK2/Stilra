"""Check retained Files rows through the desktop's real scroll and capture paths."""

import subprocess

from shell_cases import configuration


def scroll_retained_rows(desktop, folder, config):
    desktop.step("scroll an opaque Files list by one wheel notch")
    folder.mkdir()

    for index in range(60):
        (folder / f"scroll-item-{index:02}.txt").touch()

    config.write_text("theme {\n popover = #493366\n}\n")
    env = desktop.env | {"WM_FILES_TRACE": "1"}
    argv = ["files", "--config", str(config), str(folder)]
    bounds = (350, 150, 210, 85)
    hover = (350, 365, 210, 70)

    # The retained viewport path uses opaque rows at integer scale.
    with (
        configuration(desktop, "\noutput WM-1 {\n scale = 1\n}\n"),
        subprocess.Popen(argv, env=env, stderr=subprocess.PIPE) as process,
    ):
        try:
            assert any(b"files-metadata n=60 " in row for row in process.stderr)
            assert any(row.rstrip() == b"files-idle timers=0" for row in process.stderr)
            initial = desktop.until_frame(lambda _: True).crop(*hover)
            before = desktop.until_frame(
                lambda frame: frame.crop(*hover) != initial,
                trigger=lambda: desktop.pointer("move 600 390"),
            )
            expected = before.crop(bounds[0], bounds[1] + 15, *bounds[2:])
            assert expected != before.crop(*bounds), "expected visible rows before scrolling"
            # The highlight moves even when the retained rows fail to scroll.
            highlighted = before.crop(*hover)
            after = desktop.until_frame(
                lambda frame: frame.crop(*hover) != highlighted,
                trigger=lambda: desktop.pointer("scroll down"),
            )
            observed = after.crop(*bounds)
            assert observed == expected, (
                "retained rows did not translate 15 pixels",
                sum(a != b for a, b in zip(observed.data, expected.data, strict=True)),
            )
        finally:
            process.terminate()
            process.wait(timeout=10)
