"""Configuration, autostart and diagnostic flows."""

import os
import re
import shutil
import subprocess as sp
import tempfile
import time
from pathlib import Path
from session_io import dump_frame
from flow_session import BIN, HELPER, line, session
from layout_flow import BG, DIM, FOCUS


def autostart():
    rules = r'''app first {
 start = "{HELPER}" 31 --app-id "first #profile"
}
app second {
 start = "{HELPER}" 63 --app-id "second \"profile\"\\test"
 delay = 3s
 workspace = 2
 silent = yes
}
app first* {
 workspace = 3
}
app second* {
 workspace = 2
 silent = yes
}
'''.replace('{HELPER}', str(HELPER))
    before_ready = time.monotonic_ns()

    with session(config=rules, env={"WM_TEST_TIME_SCALE": "100"}) as s:
        clients = {}
        mapped = set()

        for raw in s.wm.stderr:
            words = raw.decode().strip().split(" ", 2)

            if words[0] == "app":
                clients[words[2]] = words[1]
            elif words[0] == "mapped":
                mapped.add(words[1])

            if len(mapped) == 2:
                break

        first, second = clients["first #profile"], clients['second "profile"\\test']
        s.pixels((0, 0, FOCUS), (4, 4, 31))
        s.send("Super+1")
        s.pixels((4, 4, BG))
        s.send("Super+2")
        s.pixels((4, 4, 63))
        s.client(95, "--app-id", "first manual")
        s.pixels((0, 0, FOCUS), (4, 4, 95))
        config = s.path / "config/wm/config"
        extra = f'app third {{\n start = "{HELPER}" 111 --app-id third\n}}\n'
        missing = 'app missing {\n start = /missing/wm-autostart-test\n}\n'
        updated = rules.replace("workspace = 3", "workspace = 4") + extra + missing
        config.write_text(updated)
        line(s.wm.stderr, b"'/missing/wm-autostart-test' was not found")
        line(s.wm.stderr, b"mapped ")
        banner(s)
        config.write_text(updated)
        line(s.wm.stderr, b"config ok$")
        s.client(127, "--app-id", "first after reload")
        s.pixels((0, 0, FOCUS), (4, 4, 127))
        s.send("Super+3")
        s.pixels((4, 4, 111))
        trace = s.finish()
        starts = [pid for event, pid in trace if event == "autostart"]
        assert len(starts) == 3 and starts[:2] == [first, second], starts
        assert trace.count(["config", "ok"]) == 2
        assert b"was not found" not in s.wm.stderr.read()
        times = [int(row.split()[0]) for row in (s.path / "trace").read_text().splitlines()
                 if " autostart " in row]
        assert times[1] >= before_ready + 30_000_000

    with session(config="app quiet {\n silent = yes\n}\n") as s:
        quiet = s.process([HELPER, "31", "--app-id", "quiet"], stderr=sp.PIPE)
        line(quiet.stderr, b"mapped ")
        s.pixels((0, 0, DIM), (4, 4, 31))
        s.send("Super+Right")
        line(quiet.stderr, b"entered")
        s.pixels((0, 0, FOCUS))
        s.finish()


def overrides():
    with session("--mod","alt",env={"WM_TERMINAL":f"{HELPER} 95","WM_LAUNCHER":f"{HELPER} 255"},config="terminal = missing-terminal\nlauncher = missing-launcher\nlayout center {\n columns = 1 2 1\n fill = middle\n empty = keep\n}") as s:
        s.send("Alt+Return")
        line(s.wm.stderr,b"entered")
        s.pixels((0,0,BG),(80,0,FOCUS),(82,2,95))
        s.send("Super+f")
        s.pixels((0,0,BG))
        s.send("Alt+Space")
        line(s.wm.stderr,b"entered")
        s.pixels((160,120,255))
        s.finish("Alt")

    with session("--mod", "alt", config=f"""terminal = {HELPER} 95
launcher = {HELPER} 255
keybinds {{
    Mod+T = terminal
    Mod+L = launcher
    F1 = focus left
    F2 = move up
    F3 = layout next
    F4 = layout prev
    F5 = workspace 10
    F6 = send 10
    F7 = close
    F8 = exit
}}""") as s:
        s.send("Alt+T")
        line(s.wm.stderr, b"entered")
        s.pixels((16,16,95))
        s.send("Alt+L")
        line(s.wm.stderr, b"entered")
        s.pixels((160,120,255))
        s.finish("Alt")

    with session("--launcher", f"{HELPER} 127", config="") as s:
        config_path = Path(s.env["XDG_CONFIG_HOME"]) / "wm/config"
        config_path.write_text(f"terminal = {HELPER} 31\nlauncher = {HELPER} 63\n")
        line(s.wm.stderr, b"^config ok$")
        s.send("Super+Return")
        line(s.wm.stderr, b"entered")
        s.pixels((16,16,31))
        s.send("Super+Space")
        line(s.wm.stderr, b"entered")
        s.pixels((16,16,127))
        s.finish()


def invalid():
    with session(env={"WM_TEST_TIME_SCALE": "100"}, config="terminal = missing-term-test\nlauncher = missing-launch-test") as s:
        for key, setting, exe in [("Super+Return", "terminal", "missing-term-test"), ("Super+Space", "launcher", "missing-launch-test")]:
            s.send(key)
            path = Path(s.env["XDG_CONFIG_HOME"]) / "wm/config"
            line(s.wm.stderr, re.escape(f"'{exe}' was not found. Set {setting} = <program> in {path}.".encode()))
            banner(s)

        line(s.wm.stderr, b"shortcut notice expired")
        s.pixels((160,16,BG))
        s.finish()

    with tempfile.TemporaryDirectory(prefix="wm-invalid-") as directory:
        config = Path(directory) / "wm/config"
        config.parent.mkdir()
        bad = "termnal = foot\nkeybinds {\n Mod+Retun = termnal\n Mod+T fullscreen\n}\n}"
        check = [BIN / "wm", "--check-config", config]
        env = dict(os.environ, XDG_RUNTIME_DIR=directory)
        config.write_text("panel {}\ntheme {\n accent = #12345678 # rgba\n extra = #fff\n}\n")
        valid = sp.run(check, env=env, capture_output=True, text=True)
        assert valid.returncode == 0 and "extra" in valid.stderr, valid.stderr
        config.write_text("theme {\n accent = #12345g\n}\n")
        invalid_color = sp.run(check, env=env, capture_output=True, text=True)
        assert invalid_color.returncode == 1 and "#rrggbb" in invalid_color.stderr
        config.write_text(bad)
        result = sp.run(check, env=env, capture_output=True, text=True)
        assert result.returncode == 1

        for location in ("1:1", "3:6", "3:14", "4:2", "6:1"):
            assert f"{config}:{location}:" in result.stderr, result.stderr

        for fix in ("terminal", "Return"):
            assert f"did you mean '{fix}'?" in result.stderr

        assert "termnal = foot\n^^^^^^^" in result.stderr
        sample = "audit = " + "".join(chr(i) for i in range(32, 127))

        with session("--size", "1920x1080", config=sample) as s:
            frame = dump_frame(s.fd, s.path / "frame").split(b"\n255\n", 1)[1]
            colors = [bytes(rgb) for rgb in [(30,33,40), (240,237,231), (170,174,177), (255,191,90)]]
            bg, bright, dim, accent = colors
            top = frame[16*1920*3:17*1920*3]
            left = top.index(bg) // 3
            width = top.count(bg)
            assert left == (1920-width)//2 and width <= 1920*0.7
            assert all(color in frame for color in (bright, dim, accent))
            # First lit row of the headline repeats at 2x scale.
            start = (32*1920+left+16)*3
            assert bright in frame[start:start+36]
            assert frame[start:start+36] == frame[start+1920*3:start+1920*3+36]

            # Source row 7 is below the lowercase baseline.
            for ch in "gjpqy":
                x = left + 16 + 12 * sample.index(ch)
                at = ((92 + 2 * 7) * 1920 + x) * 3
                assert dim in frame[at:at+10*3], f"missing descender on {ch}"

            s.finish()

        defaults = sp.check_output([BIN / "wm", "--default-config"], text=True, env=env)
        config.write_text(defaults)
        sp.run(check, env=env, check=True)
        assert list(Path(directory).iterdir()) == [config.parent]
        config.write_text("""layout test {
 columns = 25x% 50%
 fill = middle, 3rd
 empty = keap
}
layout test {
 columns = 1
}
app chat {
}
keybinds {
 F1 = fullscreen
 F1 = close
""")
        errors=sp.run(check,env=env,capture_output=True,text=True)
        assert errors.returncode==1

        for location, reason in [
            ("2:12","positive column width"), ("3:9","exactly three columns"),
            ("3:17","not a column"), ("4:10","not an empty-column setting"),
            ("6:8","already defined"), ("9:5","no settings"),
            ("11:1","missing its closing"), ("13:2","shortcut appears twice"),
        ]:
            assert re.search(rf"{location}: .*{reason}",errors.stderr),errors.stderr

        config.write_text("layout wide {\n colums = 1 2 1\n fill = middle, left, rigth, 20th\n}\nlayout empty { }")
        cascade = sp.run(check, env=env, capture_output=True, text=True)
        assert cascade.returncode == 1
        assert "did you mean 'columns'?" in cascade.stderr
        assert cascade.stderr.count("This layout needs column widths.") == 1
        assert "did you mean 'right'?" in cascade.stderr
        assert cascade.stderr.count("not a column") == 1
        assert ":5:8: This layout needs column widths." in cascade.stderr
        config.write_text('app chat {\n delay = 7d\n workspace = 11\n silent = yse\n strat = x\n start = cmd "open\n}\nterminal = cmd "open\n')
        errors = sp.run(check, env=env, capture_output=True, text=True)

        for location in ("2:10", "3:14", "4:11", "5:2", "6:10", "8:12"):
            assert f"{config}:{location}:" in errors.stderr, errors.stderr

        for fix in ("yes", "start"):
            assert f"did you mean '{fix}'?" in errors.stderr

        config.write_bytes(b"# first line\nterminal = \xff\nlauncher = \xff")
        encoding = sp.run(check, env=env, capture_output=True, text=True)
        assert encoding.returncode == 1

        for location in ("2:12", "3:12"):
            assert f"{config}:{location}: This character is not valid UTF-8." in encoding.stderr

        for source in (None, defaults, bad):
            with session(config=source) as s:
                s.client(31)

                if source == bad:
                    line(s.wm.stderr, b"did you mean 'terminal'")
                    banner(s)

                s.send("Super+f")
                s.pixels((319,239,31))
                s.finish()

    with session() as s:
        target = s.client(31, "listener", "editor")
        path = Path(s.env["XDG_CONFIG_HOME"]) / "wm/config"
        path.parent.mkdir(parents=True)
        path.write_text("keybinds {\n F1 = fullscreen\n}")
        line(s.wm.stderr, b"^config ok$")
        s.send("F1")
        s.pixels((0,0,31))
        path.write_text("colums = 1")
        line(s.wm.stderr, b"'colums' is not a setting")
        line(s.wm.stderr, b"^config error$")
        banner(s)
        s.send("F1", "z")
        line(target.stderr, b"key 44")
        s.pixels((319,239,FOCUS))
        replacement=path.with_suffix(".new")
        replacement.write_text("keybinds {\n F2 = fullscreen\n}")
        replacement.replace(path)
        written=time.monotonic_ns()
        line(s.wm.stderr, b"^config ok$")
        s.pixels((0,0,FOCUS))
        s.send("F2")
        s.pixels((0,0,31))
        s.finish()
        applied=int([l for l in (s.path/"trace").read_text().splitlines() if l.endswith(" config ok")][-1].split()[0])
        print(f"rename completion to active config: {(applied-written)/1000:.1f} us")


def banner(s):
    data = s.pixels((160,16,bytes([30,33,40])))
    assert bytes([240,237,231]) in data


def panel_config():
    config = "panel {\n font = Noto Sans\n}\ntheme {\n accent = #12345678 # accent\n}\n"

    with tempfile.TemporaryDirectory() as directory:
        wm = Path(directory) / "wm"
        shutil.copyfile(BIN / "wm", wm)
        wm.chmod(0o755)
        stub = wm.with_name("panel")
        hold = wm.with_name("hold")
        os.mkfifo(hold)
        stub.write_text('#!/bin/sh\necho "panel $$ $*" >&2\nexec cat "$PANEL_TEST_FIFO"\n')
        stub.chmod(0o755)

        with session(wm=wm, config=config, env={"PANEL_TEST_FIFO": str(hold)}) as s:
            path = s.path / "config/wm/config"
            pattern = rb"panel (\d+) --config " + re.escape(os.fsencode(path)) + b"$"
            pid = next(int(match[1]) for row in s.wm.stderr if (match := re.search(pattern, row)))
            path.write_text(config.replace("Noto Sans", "Sans"))
            line(s.wm.stderr, b"config ok$")
            os.kill(pid, 0)
            path.write_text("")
            line(s.wm.stderr, b"config ok$")
            assert not Path(f"/proc/{pid}").exists()
            s.finish()
