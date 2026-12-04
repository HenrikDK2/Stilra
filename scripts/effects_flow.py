"""Measure edge spread and verify window effects in private compositor sessions."""
import math
from pathlib import Path
from statistics import mean, pvariance

from wallpaper_flow import launch


def run(session, binary, line):
    frosted = []
    for _ in range(2):
        with session(config="window {\n opacity = 50%\n}\napp glass {\n opacity = 100%\n}\n") as s:
            path = Path(s.env["XDG_CONFIG_HOME"]) / "wm/config"
            def configure(opacity, radius=0, frost=0):
                path.write_text(f"window {{\n opacity = {opacity}%\n blur = {radius}\n frost = {frost}%\n}}\n")
                line(s.wm.stderr, b"^config ok$")
            image = s.path / "edge.ppm"
            image.write_bytes(b"P6\n320 1\n255\n" + bytes([0]*480+[255]*480))
            launch(s, binary, line, "-i", str(image), "-m", "stretch")
            background = s.pixels()
            s.client(96, "--app-id", "glass")
            focus = bytes([68,164,218])
            s.pixels((0,0,focus),(8,8,96),(310,8,96))
            configure(50)
            frame = s.pixels((0,0,focus))
            for x in (8,310):
                i = (8*320+x)*3
                assert abs(frame[i]-(96+background[i])/2) <= 1
            configure(0)
            s.pixels((8,8,0),(310,8,255),(0,0,focus))
            configure(0,20)
            data = s.pixels((0,0,focus))
            row = list(data[120*320*3:121*320*3:3])
            assert 10 <= sum(24 < n < 231 for n in row[2:-2]) <= 80
            # Compare the central row to a sampled Gaussian convolution of the
            # wallpaper frame, including any resampling by the wallpaper client.
            sigma = 12
            weights = [math.exp(-j*j/(2*sigma*sigma)) for j in range(-48,49)]
            original = background[120*320*3:121*320*3:3]
            errors = [abs(row[x]-sum(w*original[min(319,max(0,x+j))] for j,w in zip(range(-48,49),weights))/sum(weights)) for x in range(2,318)]
            assert max(errors) < 28 and mean(errors) < 3, (max(errors),mean(errors))
            configure(0,20,50)
            data = s.pixels((0,0,focus))
            flat = data[120*320*3+12:120*320*3+180:3]
            assert 90 < mean(flat) < 103 and 1 < pvariance(flat) < 12
            frosted.append(data)
            s.send("Super+F")
            s.pixels((0,0,96),(8,8,96))
            assert any(e[0]=="blur" for e in s.finish())
    assert frosted[0] == frosted[1]
    print(f"radius 20, Gaussian sigma 12: max {max(errors):.2f}, mean {mean(errors):.2f} levels")
