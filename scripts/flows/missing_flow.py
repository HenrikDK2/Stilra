"""wm runs with every optional component absent: each feature stays off, wm keeps running."""

import shutil

from flow_session import BIN, scratch, session


def missing_components():
    with scratch("wm-missing-") as root:
        # Only the compositor binary: no sibling component, nothing on PATH.
        installed = root / "install"
        empty = root / "empty-path"
        installed.mkdir()
        empty.mkdir()
        wm = installed / "wm"
        shutil.copy(BIN / "wm", wm)
        env = {"PATH": str(empty), "WM_PORTAL": None, "WM_TEST_COMPANIONS": None}

        with session(env=env, wm=wm) as s:
            config = (s.path / "config/stilra/config").read_text()

            for block in ("panel", "wallpaper", "theme", "screenshare"):
                assert f"\n{block} {{" not in config

            # Print: no portal to ask. Super+E, Super+Return: missing programs show notices.
            s.send("Print")
            output = bytearray()

            for key, program in (("Super+E", b"files"), ("Super+Return", b"foot")):
                s.send(key)

                for row in s.wm.stderr:
                    output.extend(row)

                    if b"'" + program + b"' was not found" in row:
                        break
                else:
                    raise AssertionError(f"missing shortcut notice for {program!r}")

            s.finish()
            output.extend(s.wm.stderr.read())
            assert b"failed" not in output and b"not found:" not in output, output
