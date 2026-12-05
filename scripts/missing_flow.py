"""wm runs with every optional component absent: each feature stays off, wm keeps running."""

import shutil

from flow_session import BIN, line, scratch, session

# One notice per component, logged once at start.
ABSENT = {
    b"wm-portal not found": "portal",
    b"wallpaper not found": "wallpaper",
    b"panel not found": "panel",
}


def missing_components():
    with scratch("wm-missing-") as root:
        # Only the compositor binary: no sibling component, nothing on PATH.
        installed = root / "install"
        empty = root / "empty-path"
        installed.mkdir()
        empty.mkdir()
        wm = installed / "wm"
        shutil.copy(BIN / "wm", wm)
        picture = root / "pic.ppm"
        picture.write_bytes(b"P6 1 1 255 " + bytes.fromhex("ff8800"))
        config = f"wallpaper {{\n path = {picture}\n}}\n"
        # No panel setting: the default start finds no binary.
        env = {"PATH": str(empty), "WM_PORTAL": None, "WM_TEST_COMPANIONS": None}

        with session(config=config, env=env, wm=wm) as s:
            pending = set(ABSENT.values())

            while pending:
                raw = s.wm.stderr.readline()
                assert raw, f"EOF before notices for {pending}"
                pending -= {name for text, name in ABSENT.items() if text in raw}

            # Print: no portal to ask. Super+E, Super+Return: missing programs show notices.
            # The notices prove wm handled each key and its loop is alive.
            s.send("Print")
            s.send("Super+E")
            line(s.wm.stderr, b"'files' was not found")
            s.send("Super+Return")
            line(s.wm.stderr, b"'foot' was not found")
            s.finish()
            rest = s.wm.stderr.read()
            assert b"failed" not in rest, rest

            for text in ABSENT:
                assert text not in rest, rest
