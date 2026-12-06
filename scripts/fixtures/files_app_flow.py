"""Browse real files through a standalone client on a private compositor."""

import subprocess as sp
from contextlib import contextmanager
from pathlib import Path

from flow_session import BIN, session
from panel_fixture import broker

FONT = Path(__file__).resolve().parents[2] / "libs/toolkit/font/tests/fixtures/NotoSans.ttf"
CONFIG = f"panel = off\npanel {{\n    font = {FONT}\n}}\n"
SIZE = "1280x800"


@contextmanager
def files_session(
    *,
    size=SIZE,
    config=CONFIG,
    prepare=lambda _: None,
    wm_config="",
    wm_env=None,
    app_env=None,
    home=None,
    session_bus=False,
    start_path=None,
):
    with session(
        "--size", size, config=wm_config, env={"WM_BENCH_SIZE": size, **(wm_env or {})}
    ) as display:
        home = home or display.path / "home"
        home.mkdir()
        prepare(home)
        config_path = display.path / "files-config"
        config_path.write_text(config)
        env = {
            "HOME": str(home),
            "XDG_CONFIG_HOME": str(display.path / "app-config"),
            "XDG_STATE_HOME": str(display.path / "app-state"),
            "XDG_DATA_HOME": str(display.path / "app-data"),
            "XDG_CACHE_HOME": str(display.path / "app-cache"),
            "WM_FILES_TRACE": "1",
            **(app_env or {}),
        }

        if session_bus:
            broker(display, display.env["DBUS_SESSION_BUS_ADDRESS"])

        command = [BIN / "files", "--config", config_path]

        if start_path is not None:
            command.append(start_path)

        app = display.process(
            command,
            env=env,
            stdout=sp.PIPE,
            stderr=sp.PIPE,
        )
        yield display, app, home, config_path
