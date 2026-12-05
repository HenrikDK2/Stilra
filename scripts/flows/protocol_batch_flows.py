"""Flows for small compositor protocols: decoration, buffers, hints, dialogs, timing."""

import subprocess as sp

from client_protocol_flows import non_pointer_drag, pointer_stream, toplevel_drag, touch_popup
from flow_session import HELPER, line, session
from layout_flow import BG


def decoration():
    with session() as s:
        client = s.process([HELPER, "proto-decoration"], stderr=sp.PIPE)

        # The first configure, then one answer each to `set_mode` and `unset_mode`.
        for _ in range(3):
            line(client.stderr, b"decoration Value\\(ServerSide\\)")

        line(client.stderr, b"decoration Value\\(ServerSide\\)")
        line(client.stderr, b"decoration error")
        assert client.wait() == 0
        s.finish()


def single_pixel():
    check_single_pixel("software")


def single_pixel_vk():
    check_single_pixel("vulkan")


def check_single_pixel(renderer):
    with session("--renderer", renderer, env={"WM_VK_RENDER_NODE": "0"}) as s:
        client = s.process([HELPER, "single-pixel"], stdin=sp.PIPE, stderr=sp.PIPE)

        def send(command):
            client.stdin.write(f"{command}\n".encode())
            client.stdin.flush()
            line(client.stderr, b"solid applied")

        def color(r, g, b, a):
            send(f"color {r} {g} {b} {a}")

        send("viewport 40 30")
        color(70 << 24, 70 << 24, 70 << 24, 255 << 24)
        frame = s.frame((149, 99, 70), (150, 100, BG))
        assert frame.pixel(110, 70) == (70, 70, 70)
        send("viewport 100 100")

        # An opaque pixel fills exactly the viewport destination, 100x100 at (110, 70).
        color(90 << 24, 90 << 24, 90 << 24, 255 << 24)
        frame = s.frame((160, 120, 90))

        for x, y in [(110, 70), (209, 70), (110, 169), (209, 169), (160, 120)]:
            assert frame.pixel(x, y) == (90, 90, 90), (x, y, frame.pixel(x, y))

        for x, y in [(109, 70), (210, 70), (110, 69), (110, 170)]:
            assert frame.pixel(x, y) == tuple(BG), (x, y, frame.pixel(x, y))

        # Premultiplied half alpha: the channels add the background's remainder.
        color(64 << 24, 0, 32 << 24, 128 << 24)
        pixel = s.frame().pixel(160, 120)

        for got, source, under in zip(pixel, (64, 0, 32), BG):
            assert abs(got - (source + under * 127 // 255)) <= 2, pixel

        # Fully transparent leaves the background.
        color(0, 0, 0, 0)
        s.frame((160, 120, BG))

        # The client exits when its input closes; its surface leaves with it.
        client.stdin.close()
        assert client.wait() == 0
        s.finish()


def alpha_modifier():
    with session() as s:
        client = s.process([HELPER, "single-pixel"], stdin=sp.PIPE, stderr=sp.PIPE)

        def send(command):
            client.stdin.write(f"{command}\n".encode())
            client.stdin.flush()
            line(client.stderr, b"solid applied")

        def assert_mix(percent):
            pixel = s.frame().pixel(160, 120)

            for got, under in zip(pixel, BG):
                expected = (90 * percent + under * (100 - percent)) / 100
                assert abs(got - expected) <= 2, (percent, pixel)

        send(f"color {90 << 24} {90 << 24} {90 << 24} {255 << 24}")
        assert_mix(100)

        # The factor takes effect on the commit, as a share of full opacity.
        send(f"alpha {1 << 31}")
        assert_mix(50)
        send(f"alpha {(1 << 32) // 4}")
        assert_mix(25)
        send("alpha 0")
        assert_mix(0)

        white = 255 << 24
        send(f"color {white} {white} {white} {white}")
        send(f"alpha {(1 << 32) * 49 // 10000}")
        s.frame((160, 120, bytes(channel + 1 for channel in BG)))

        # Removing the modifier restores the surface at the next commit.
        send("alpha-destroy")
        s.frame((160, 120, 255))

        client.stdin.close()
        assert client.wait() == 0
        s.finish()


def layer_subsurface():
    with session() as s:
        panel = s.process([HELPER, "input"], stderr=sp.PIPE)
        line(panel.stderr, b"input ready")
        overlay = s.process([HELPER, "input-layer-child"], stderr=sp.PIPE)
        line(overlay.stderr, b"input ready")

        s.frame((95, 95, 200))
        pointer = pointer_stream(s)
        pointer("move", 95, 95)
        pointer("move", 96, 96)
        line(overlay.stderr, rb"^motion 16 16$")
        s.finish()


def content_type():
    for kind, config, expected in (
        ("game", None, ["vsync", "async", "vsync"]),
        ("game", "allow-tearing = off\n", ["vsync"]),
        ("video", None, ["vsync"]),
        ("photo", None, ["vsync"]),
    ):
        with session(config=config if config is not None else "allow-tearing = on\n") as s:
            client = s.process([HELPER, "95", "fullscreen-initial", kind], stderr=sp.PIPE)
            line(client.stderr, b"entered")
            assert s.pixels() == bytes([95]) * (320 * 240 * 3)

            if kind == "game" and config is None:
                (s.path / "config/stilra/config").write_text("allow-tearing = off\n")
                line(s.wm.stderr, rb"^config ok$")
                assert s.pixels() == bytes([95]) * (320 * 240 * 3)

            s.send("2")
            line(client.stderr, rb"fullscreen=false")
            s.pixels()
            events = s.finish()

            # The hint is stored per surface; only `game` may flip async without tearing control.
            assert [row[2] for row in events if row[0] == "content-type"] == [kind], events
            assert [row[1] for row in events if row[0] == "flip"] == expected, events

            if kind == "game" and config is None:
                reload = events.index(["config", "ok"])
                restored = events.index(["flip", "vsync"], reload)
                left_fullscreen = next(
                    i for i, row in enumerate(events) if row[0] == "unfullscreen"
                )
                assert restored < left_fullscreen


def dialog():
    with session() as s:
        pointer = pointer_stream(s)
        client = s.process([HELPER, "proto-dialog"], stdin=sp.PIPE, stderr=sp.PIPE)

        def settled():
            """Client output up to the next `dialog ready|applied` line."""
            lines = []

            for raw in client.stderr:
                lines.append(raw.decode().strip())

                if lines[-1].startswith("dialog "):
                    return lines

            raise AssertionError("client ended")

        def command(text):
            client.stdin.write(f"{text}\n".encode())
            client.stdin.flush()

            return settled()

        # The dialog maps last and takes the keyboard.
        assert settled()[-1] == "dialog ready focus=child"

        # Modal: the pointer passes over the parent's surface; focus stays on the dialog.
        pointer("move", 30, 30)
        seen = command("sync")
        assert seen == ["dialog applied focus=child"], seen

        # Not modal: the parent takes pointer focus and the keyboard again.
        assert command("unmodal")[-1] == "dialog applied focus=child"
        pointer("move", 32, 32)
        seen = command("sync")
        assert seen[-1] == "dialog applied focus=parent", seen
        assert any(row.startswith("pointer enter") for row in seen), seen

        # Modal again: the keyboard returns to the dialog at once.
        assert command("modal")[-1] == "dialog applied focus=child"
        pointer("move", 34, 34)
        seen = command("sync")
        assert not any(row.startswith("pointer enter") for row in seen), seen
        assert seen[-1] == "dialog applied focus=child", seen

        # One dialog object per toplevel.
        client.stdin.write(b"duplicate\n")
        client.stdin.flush()
        line(client.stderr, b"dialog error")
        assert client.wait() == 0
        s.finish()


def system_bell():
    # The configured command starts on a ring; each ring is traced.
    with session(config=f"bell = {HELPER} bell-hook\n") as s:
        client = s.process([HELPER, "proto-bell"], stderr=sp.PIPE)
        line(client.stderr, b"bell rung")
        line(s.wm.stderr, b"bell hook")
        assert client.wait() == 0
        rings = [row[1:] for row in s.finish() if row[0] == "bell"]

    surface = rings[0][0]
    assert surface.startswith("surface=") and surface != "surface=-", rings
    assert rings == [[surface], ["surface=-"], [surface]], rings

    # VISUAL bell is disabled by default.
    with session() as s:
        client = s.process([HELPER, "proto-bell-output"], stderr=sp.PIPE)
        line(client.stderr, b"bell rung")
        assert client.wait() == 0
        s.frame((10, 10, BG))
        assert [row[1:] for row in s.finish() if row[0] == "bell"] == [["surface=-"]]

    with session(config="bell-flash = on\n") as s:
        client = s.process([HELPER, "proto-bell-output"], stderr=sp.PIPE)
        line(client.stderr, b"bell rung")
        flash = bytes((channel * 207 + 255 * 48 + 127) // 255 for channel in BG)
        s.frame((10, 10, flash))
        assert client.wait() == 0
        s.finish()


def toplevel_tag():
    rule = "app tag:glass {\n opacity = 50%\n}\n"

    # A window tagged `glass` gets the rule, whatever its app id.
    with session(config=rule) as s:
        s.client(96, "--tag", "glass")
        frame = s.frame()

        for got, under in zip(frame.pixel(8, 8), BG):
            assert abs(got - (96 + under) / 2) <= 1, frame.pixel(8, 8)

        s.finish()

    # The app id `glass` is not the tag `glass`.
    with session(config=rule) as s:
        s.client(96, "--app-id", "glass")
        s.frame((8, 8, 96))
        s.finish()


def security_context():
    # Globals acting on the whole session; sandboxed clients must not see them.
    privileged = {
        "ext_data_control_manager_v1",
        "ext_foreign_toplevel_list_v1",
        "ext_foreign_toplevel_image_capture_source_manager_v1",
        "ext_image_copy_capture_manager_v1",
        "ext_output_image_capture_source_manager_v1",
        "ext_workspace_manager_v1",
        "wm_panel_v1",
        "wm_share_launcher_v1",
        "wp_security_context_manager_v1",
        "wp_drm_lease_device_v1",
        "zwlr_data_control_manager_v1",
        "zwlr_foreign_toplevel_manager_v1",
        "zwlr_layer_shell_v1",
        "zwlr_screencopy_manager_v1",
        "zwlr_virtual_pointer_manager_v1",
        "zwp_input_method_manager_v2",
        "zwp_virtual_keyboard_manager_v1",
    }
    ordinary = {
        "wl_compositor",
        "wl_seat",
        "wl_shm",
        "xdg_wm_base",
        "wp_viewporter",
        "xdg_toplevel_drag_manager_v1",
        "wp_fifo_manager_v1",
        "wp_commit_timing_manager_v1",
    }

    with session("--planes", "default", "--kms-fake", "default") as s:
        client = s.process([HELPER, "security-context"], stderr=sp.PIPE)
        sandbox = line(client.stderr, b"^globals sandbox ").split()[2:]
        normal = line(client.stderr, b"^globals normal ").split()[2:]
        line(client.stderr, b"listener closed")
        assert client.wait() == 0
        s.pixels()
        events = s.finish()

    sandbox = {name.decode() for name in sandbox}
    normal = {name.decode() for name in normal}
    assert ordinary <= sandbox, sandbox
    assert not privileged & sandbox, privileged & sandbox
    assert "wp_drm_lease_device_v1" in normal
    # An ordinary connection still sees them.
    visible = {
        "ext_data_control_manager_v1",
        "ext_image_copy_capture_manager_v1",
        "ext_workspace_manager_v1",
        "wp_security_context_manager_v1",
        "zwlr_layer_shell_v1",
        "zwlr_screencopy_manager_v1",
        "zwp_virtual_keyboard_manager_v1",
    }
    assert ordinary | visible <= normal, normal

    # The listener starts on commit and stops when its close fd hangs up.
    rows = [row[1:] for row in events if row[0] == "security-context"]
    label = "app=org.flow.Sandbox engine=flow instance=one".split()
    assert rows == [label + ["listen"], label + ["close"]], rows


def foreign_export():
    with session() as s:
        client = s.process([HELPER, "proto-export"], stderr=sp.PIPE)
        line(client.stderr, b"^parented$")
        line(client.stderr, b"^imported destroyed$")

        # An unknown handle gives an inert imported object at once.
        line(client.stderr, b"^imported destroyed$")
        assert client.wait() == 0
        floats = [row[1] for row in s.finish() if row[0] == "float"]

    # `set_parent_of` floats exactly the child, like `xdg_toplevel.set_parent`.
    assert len(floats) == 1 and floats[0].endswith(":1"), floats


def drm_lease():
    with session() as s:
        assert s.process([HELPER, "drm-lease-absent"]).wait() == 0
        s.finish()

    with session("--planes", "default", "--kms-fake", "default") as s:
        assert s.process([HELPER, "drm-lease-fake"]).wait() == 0
        watcher = s.process([HELPER, "drm-lease-watch"], stderr=sp.PIPE)
        line(watcher.stderr, b"lease watching")
        owner = s.process([HELPER, "drm-lease-owner"], stdin=sp.PIPE, stderr=sp.PIPE)
        line(owner.stderr, b"lease granted")
        owner.stdin.close()
        assert owner.wait() == 0
        _, errors = watcher.communicate()
        assert watcher.returncode == 0, errors
        s.finish()


def fifo(size="320x240"):
    with session("--refresh", "120", "--size", size) as s:
        client = s.process([HELPER, "75", "presentation", "fifo"], stderr=sp.PIPE)
        _, output = client.communicate()
        assert client.returncode == 0, output
        rows = [row.split() for row in output.splitlines() if row.startswith(b"presented ")]
        assert [int(row[1]) for row in rows] == [1, 2], output
        assert int(rows[1][4]) > int(rows[0][4]), rows
        s.finish()
        return int(rows[1][2]) - int(rows[0][2])


def commit_timing(size="320x240"):
    with session("--refresh", "120", "--size", size) as s:
        client = s.process([HELPER, "75", "presentation", "timed"], stderr=sp.PIPE)
        deadline = int(line(client.stderr, b"^deadline ").split()[1])
        presented = int(line(client.stderr, b"^presented 1 ").split()[2])
        assert presented >= deadline, (presented, deadline)
        assert client.wait() == 0
        s.finish()
        return presented - deadline


def timed_tree(size="320x240"):
    with session("--refresh", "120", "--size", size) as s:
        client = s.process([HELPER, "75", "presentation", "timed-tree"], stderr=sp.PIPE)
        _, output = client.communicate()
        assert client.returncode == 0, output
        deadline = int(
            next(row.split()[1] for row in output.splitlines() if row.startswith(b"deadline "))
        )
        rows = [row.split() for row in output.splitlines() if row.startswith(b"presented ")]
        assert b"discarded 4" in output.splitlines(), output
        assert rows.pop()[1] == b"5", output
        assert sorted(int(row[1]) for row in rows) == [1, 2], output
        assert all(int(row[2]) >= deadline for row in rows), (deadline, rows)
        assert rows[0][4] == rows[1][4], rows
        s.finish()
        return int(rows[0][2]) - deadline


def named_flows():
    """Protocol batch flows by name, for the session-smoke runner."""
    return {
        "decoration": decoration,
        "single-pixel": single_pixel,
        "alpha-modifier": alpha_modifier,
        "layer-subsurface": layer_subsurface,
        "content-type": content_type,
        "dialog": dialog,
        "system-bell": system_bell,
        "toplevel-tag": toplevel_tag,
        "security-context": security_context,
        "foreign-export": foreign_export,
        "drm-lease": drm_lease,
        "fifo": fifo,
        "commit-timing": commit_timing,
        "timed-tree": timed_tree,
        "toplevel-drag": toplevel_drag,
        "non-pointer-drag": non_pointer_drag,
        "touch-popup": touch_popup,
    }
