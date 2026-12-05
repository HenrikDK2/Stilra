"""wm runs with every optional component absent: each feature stays off, wm keeps running."""

import shutil

from flow_session import BIN, line, scratch, session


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


def default_terminal():
    with scratch("wm-terminal-") as root:
        shell = shutil.which("sh")
        assert shell

        for name in ("alacritty", "foot"):
            program = root / name
            program.write_text(f"#!{shell}\nprintf 'launched {name}\\n' >&2\n")
            program.chmod(0o755)

        env = {"PATH": str(root), "WM_TERMINAL": None}

        for name, mode in ((b"alacritty", 0o755), (b"foot", 0o644)):
            (root / "alacritty").chmod(mode)

            with session(env=env) as s:
                s.send("Super+Return")
                launch = line(s.wm.stderr, rb"^launched (alacritty|foot)$")
                assert launch.strip() == b"launched " + name
                s.finish()
