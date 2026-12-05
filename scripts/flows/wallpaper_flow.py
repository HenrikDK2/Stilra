"""Wallpaper client flows against a private headless compositor."""

import hashlib
import signal
import struct
import subprocess as sp
import zlib
from pathlib import Path

from flow_session import scratch
from frame_pixels import Frame
from session_io import recorded_frames


def png(kind, depth, interlace):
    """Pack patterned samples in scanline or Adam7 order, including transparency."""

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    w, h = 9, 7
    channels = {0: 1, 2: 3, 3: 1, 4: 2, 6: 4}[kind]
    passes = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4),
              (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)] if interlace else [(0, 0, 1, 1)]
    raw = bytearray()

    for x, y, dx, dy in passes:
        cols = len(range(x, w, dx))

        if cols:
            for sy in range(y, h, dy):
                raw.append(0)
                bits = []

                for sx in range(x, w, dx):
                    for ch in range(channels):
                        level = (sx + sy + ch + (sx >> (ch % 3))) % 2
                        value = level * (1 if kind == 3 else (1 << depth) - 1)
                        bits.extend((value >> n) & 1 for n in reversed(range(depth)))

                bits.extend([0] * (-len(bits) % 8))
                raw.extend(sum(bits[i+j] << (7-j) for j in range(8)) for i in range(0,len(bits),8))

    hdr = struct.pack(">IIBBBBB", w, h, depth, kind, 0, 0, interlace)
    palette = chunk(b"PLTE", bytes.fromhex("ff8800ccaa22")) if kind == 3 else b""

    if kind in (0, 2, 3):
        palette += chunk(b"tRNS", {0: bytes(2), 2: bytes(6), 3: bytes([255,0])}[kind])

    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", hdr) + palette + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b"")


def launch(s, binary, line, *args):
    env = {"WAYLAND_DEBUG": "1", "XDG_CONFIG_HOME": str(s.path / "wallpaper-config")}
    p = s.process([binary, *args], env=env, stderr=sp.PIPE)
    line(p.stderr, rb"wl_surface.*\.enter")

    return p


def retire(p):
    p.send_signal(signal.SIGTERM)
    assert p.wait() == 0


def configured(session, wm, line):
    import os

    with scratch() as home:
        (home / "pic.ppm").write_bytes(b"P6 1 1 255 " + bytes.fromhex("ff8800"))
        layout = "layout center {\n columns = 1 2 1\n fill = middle\n empty = keep\n}\n"
        block = "wallpaper {\n path = ~/pic.ppm\n mode = fill\n color = #010203 # RGB\n}\n"

        with session(config=layout+block, env={"HOME":str(home), "WAYLAND_DEBUG":"client"}) as s:
            s.env.pop("WAYLAND_DEBUG")
            path = Path(s.env["XDG_CONFIG_HOME"]) / "stilra/config"

            def child():
                return Path(f"/proc/{s.wm.pid}/task/{s.wm.pid}/children").read_text().split()

            def save(text):
                staged = path.with_suffix(".tmp")
                staged.write_text(text)
                os.replace(staged, path)
                line(s.wm.stderr, b"config ok$")
            line(s.wm.stderr, rb"wl_surface.*\.enter")
            pid, = child()
            s.client(40)
            s.pixels((0,0,bytes.fromhex("ff8800")), (160,120,40))
            save(layout+block)
            assert child() == [pid]
            save(layout+block.replace("fill", "center"))
            line(s.wm.stderr, rb"wl_surface.*\.enter")
            s.pixels((0,0,bytes.fromhex("010203")), (160,120,40))
            s.send("Super+2")
            s.pixels((159,119,bytes.fromhex("ff8800")), (160,120,bytes.fromhex("010203")))
            save(layout + "wallpaper = off\n")
            assert child() == []

            # A child can leave a partial debug line on the shared stderr pipe.
            with open(f"/proc/{s.wm.pid}/fd/2", "wb", buffering=0) as stderr:
                stderr.write(b"[wallpaper]")

            save(layout + "wallpaper = off\n")
            save(layout+block)
            line(s.wm.stderr, rb"wl_surface.*\.enter")
            os.kill(int(child()[0]), signal.SIGKILL)
            line(s.wm.stderr, rb"wl_surface.*\.enter")
            os.kill(int(child()[0]), signal.SIGKILL)
            line(s.wm.stderr, b"Wallpaper failed:")
            assert child() == []
            path.with_suffix(".bad").write_text("wallpaper {\n mode = fil\n color = #abc\n transition = fde\n duration = 600\n order = sortd\n}\n")
            result = sp.run([wm,"--check-config",path.with_suffix(".bad")],env=s.env,capture_output=True,text=True)
            assert result.returncode and all(t in result.stderr for t in ("did you mean 'fill'", "did you mean 'fade'", "did you mean 'sorted'", "did you mean '#aabbcc'", "did you mean '600ms'")), result.stderr
            s.finish()


def wallpaper(session, binary, line):
    with session(config="layout center {\n columns = 1 2 1\n fill = middle\n empty = keep\n}") as s:
        image = s.path / "test.ppm"
        image.write_bytes(Frame(2, 1, bytes([255, 0, 0, 0, 0, 255])).ppm())
        red, blue, bg = b"\xff\0\0", b"\0\0\xff", bytes.fromhex("010203")
        samples = {
            "center": [(159, 119, red), (160, 119, blue), (0, 0, bg)],
            "tile": [(0, 0, red), (319, 239, blue)],
            "fill": [(0, 0, red), (319, 239, blue)],
            "fit": [(0, 0, bg), (0, 40, red), (319, 199, blue)],
            "stretch": [(0, 0, red), (319, 239, blue)],
            "solid": [(0, 0, bg), (319, 239, bg)],
        }

        for mode, points in samples.items():
            p = launch(s, binary, line, "-i", image, "-m", mode, "-c", "#010203")
            s.pixels(*points)

            if mode == "solid":
                s.client(40)
                s.pixels((0, 0, bg), (160, 120, 40))
                line(p.stderr, rb"wl_buffer.*\.release")
                s.send("Super+2")
                s.pixels((160, 120, bg))

            retire(p)

        twins = s.path / "twins"
        twins.mkdir()

        for name in ("a.pgm", "b.pgm"):
            (twins / name).write_bytes(b"P5 1 1 255 " + bytes([90]))

        p = launch(s, binary, line, "-i", twins, "--interval", "1ms",
                   "--duration", "1ms", "--transition", "slide")
        line(p.stderr, rb"wl_surface.*\.frame\(")
        line(p.stderr, rb"wl_buffer.*release")

        for event in p.stderr:
            assert b".damage_buffer(" not in event, event

            if b"wl_buffer" in event and b"release" in event:
                break
        else:
            raise AssertionError("wallpaper exited during slide")

        s.pixels((0,0,90))
        retire(p)
        scoped = ["-m","solid","-c","#ffffff","-o","WM-1","-c","#123456","-o","missing","-c","#00ff00"]
        p = launch(s, binary, line, *scoped)
        s.pixels((0,0,bytes.fromhex("123456")))
        p.send_signal(signal.SIGINT)
        assert p.wait() == 0
        p = launch(s, binary, line, *scoped, "-o", "*", "-c", "#654321")
        s.pixels((0,0,bytes.fromhex("654321")))
        s.finish()
        assert p.wait() == 0


# ImageMagick reference RGB rasters, composited over #1e1e2e.
PNG_HASH = {0: '759d750a4eb096f1118f9538831c343c21086dd1be718a914c2b65183370a667', 2: 'aff442406dc75006228aa45faab7c0ea0f9c67e106e629062018d8046f7f1c1c', 3: '07252484c7c7f73c63257230df738cce7f6dcbf612ed6096f3d61bfe85bcc7ea', 4: '7613c74b102f246dd26bdfd569cc43ce0529a1bc0cdbafcf08ed0f4852d48a96', 6: 'ead1e1486d11159dd20fb69564cdacb5b9d6e8c2f26aae7de53c3cf941411c1d'}


def formats(session, binary, line):
    with session() as s:
        f = s.path / "test.png"

        for kind, depths in [(0, [1, 2, 4, 8, 16]), (2, [8, 16]), (3, [1, 2, 4, 8]), (4, [8, 16]), (6, [8, 16])]:
            for depth in depths:
                for interlace in (0, 1):
                    f.write_bytes(png(kind, depth, interlace))
                    p = launch(s, binary, line, "-i", f, "-m", "center")
                    raster = s.frame().crop(155, 116, 9, 7).data
                    assert hashlib.sha256(raster).hexdigest() == PNG_HASH[kind], (kind, depth, interlace)
                    retire(p)

        fixtures = Path(__file__).resolve().parents[2] / "packages/wm/wm-wallpaper/tests/images"

        for f in sorted(fixtures.glob("*.jpg")):
            p = launch(s, binary, line, "-i", f, "-m", "center")
            raster = s.frame().crop(143, 111, 33, 17).data
            # Independent libjpeg-turbo djpeg -rgb checksum, including Netpbm header.
            expected = {
                "gray": "4af4d1204f755181c5adc42bbd60fc548b24ab7f843cd8f208f1064401018824",
                "1x1": "74ca3546bdd269ecac82974269929525dfc3f5864f8f720d8075d588d024ab67",
                "2x1": "e6c39fd3380c0ce300fa252fab056878774837e092bdd083120049f1f057b314",
                "2x2": "4550bb613127a6bc43920993362dfdd7b6ca2b223050079704bea5060aba950b",
            }[f.stem.split("-")[0]]
            assert hashlib.sha256(b"P6\n33 17\n255\n"+raster).hexdigest() == expected, f
            retire(p)

        # Insert a little-endian EXIF IFD with orientation 6 (90 degrees clockwise).
        original = (fixtures / "gray.jpg").read_bytes()
        exif = b"Exif\0\0II" + struct.pack("<HIHHHII",42,8,1,274,3,1,6) + bytes(4)
        rotated = s.path / "rotated.jpg"
        rotated.write_bytes(original[:2] + b"\xff\xe1" + struct.pack(">H",len(exif)+2) + exif + original[2:])
        p = launch(s, binary, line, "-i", rotated, "-m", "center")
        s.pixels((151,103,128),(167,135,64),(150,103,bytes.fromhex("1e1e2e")))
        retire(p)
        broken = s.path / "corpus"
        broken.mkdir()
        good = png(2,8,0)
        offset = good.index(b"IDAT")
        data = good[offset+4:-16]

        def idat(payload):
            return good[:offset-4] + struct.pack(">I",len(payload)) + b"IDAT" + payload + struct.pack(">I",zlib.crc32(b"IDAT"+payload)) + good[-12:]
        for i, bad in enumerate([good[:7],good[:-1],good[:29]+bytes(4)+good[33:],
                                 idat(data[:-6]),idat(data[:-1]+bytes([data[-1]^1])),
                                 original[:10],original[:-2],b"P6 99999999 99999999 255 ", b"P5 2 2 255 X"]):
            (broken / f"{i}.png").write_bytes(bad)

        (broken / "z.pgm").write_bytes(b"P2 1 1 1 1")
        env = {"WAYLAND_DEBUG": "1", "XDG_CONFIG_HOME": str(s.path / "wallpaper-config")}
        proc = s.process([binary,"-i",broken,"--order","sorted"], env=env, stderr=sp.PIPE)

        try:
            errors = []
            entered = False

            for event in proc.stderr:
                _, marker, message = event.partition(b" msg=wallpaper: ")

                if marker:
                    errors.append(message)

                if b"wl_surface" in event and b".enter" in event:
                    entered = True

                if entered and len(errors) >= 9:
                    break

            assert entered and len(errors) == 9 and len(set(errors)) == 9, errors
            s.pixels((0,0,255))
        finally:
            retire(proc)

        s.finish()


def slideshow(session, binary, line, effect):
    with session("--refresh", "60") as s:
        folder = s.path / "slides"
        nested = folder / "nested"
        nested.mkdir(parents=True)
        (nested / "loop").symlink_to(folder)
        (folder / "a.ppm").write_bytes(Frame.solid(1, 1, 0).ppm())
        (nested / "b.pgm").write_bytes(b"P5\n1 1\n255\n\xff")
        p = launch(s, binary, line, "-i", folder, "--order", "sorted", "--interval",
                   "200ms", "--duration", "240ms", "--transition", effect)
        s.pixels((0, 0, 0))
        partial_damage = False
        animated = False
        requested_frame = False

        for event in p.stderr:
            if b".damage_buffer(" in event:
                damage = event.split(b".damage_buffer(")[1].split(b")")[0].split(b",")
                partial_damage |= 0 < int(damage[2]) < 320

            if b"wl_surface" in event and b".frame(" in event:
                requested_frame = True

            if b"wl_buffer" not in event or b"release" not in event:
                continue

            frame = s.frame()

            if not requested_frame:
                assert frame == Frame.solid(320, 240, 255)
                break

            requested_frame = False

            if effect == "fade":
                animated |= 0 < frame.pixel(0, 0)[0] < 255
            elif effect == "slide":
                animated |= frame.pixel(0, 0)[0] == 0 and frame.pixel(319, 0)[0] == 255
            elif effect == "wipe":
                animated |= frame.pixel(0, 0)[0] == 255 and frame.pixel(319, 0)[0] == 0
        else:
            raise AssertionError("slideshow exited")

        assert animated == (effect != "none"), effect

        if effect in ("slide","wipe"):
            assert partial_damage, effect

        retire(p)
        s.finish()

    if effect != "none":
        return

    with scratch() as frames_dir, session(
        "--size", "64x64", env={"WM_TEST_ANIMATION_FRAMES": str(frames_dir)}
    ) as s:
        folder = s.path / "slides"
        folder.mkdir()
        paths = [folder / f"{value}.ppm" for value in (45, 205)]

        for path, value in zip(paths, (45, 205)):
            path.write_bytes(Frame.solid(1, 1, value).ppm())

        p = launch(s, binary, line, "-i", folder, "--order", "random", "--interval",
                   "25ms", "--transition", "none", "-c", "#123456")
        previous = None

        for _ in range(8):
            line(p.stderr, rb"wl_buffer.*\.release,")
            sample = s.frame().pixel(0, 0)[0]
            assert sample in (45, 205) and sample != previous, (previous, sample)
            previous = sample

        frames = recorded_frames(frames_dir)

        for path in paths:
            path.unlink()

        errors = set()

        while len(errors) < len(paths):
            error = line(p.stderr, rb"wallpaper: .*\.ppm:")
            errors.add(error.split(b":", 2)[1])

        for data in frames:
            if Frame.parse(data).pixel(0, 0) == (18, 52, 86):
                break

        frames.close()
        retire(p)
        s.finish()


def named_flows(session, bin_dir, line):
    """Wallpaper flows by name, for the session-smoke runner."""
    flows = {
        "wallpaper": lambda: wallpaper(session, bin_dir / "wallpaper", line),
        "wallpaper-config": lambda: configured(session, bin_dir / "wm", line),
        "wallpaper-formats": lambda: formats(session, bin_dir / "wallpaper", line),
    }

    for effect in ("none", "fade", "slide", "wipe"):
        flows[f"wallpaper-slideshow-{effect}"] = lambda effect=effect: slideshow(
            session, bin_dir / "wallpaper", line, effect
        )

    return flows
