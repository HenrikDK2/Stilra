"""Measure edge spread and verify window effects in private compositor sessions."""
import math
import subprocess as sp
from pathlib import Path
from statistics import mean, pvariance

from wallpaper_flow import launch


def cache_flow(session, binary, line):
    with session(config="app tool {\n floating = yes\n opacity = 0%\n blur = 12\n}\n") as s:
        bg = s.process([binary.parent/"examples/flow-client","0","patch"],stdin=sp.PIPE,stderr=sp.PIPE)
        line(bg.stderr,b"background ready")
        def patch(x,y,w,h,value):
            bg.stdin.write(f"{x} {y} {w} {h} {value}\n".encode())
            bg.stdin.flush()
            line(bg.stderr,b"patch shown")
        patch(160,0,160,240,255)
        before=s.pixels()
        s.client(80,"float","tool")
        after=s.pixels()
        for y in range(240):
            for x in range(320):
                if not (118<=x<202 and 88<=y<152):
                    i=(320*y+x)*3
                    assert after[i:i+3]==before[i:i+3]
        assert 12 < after[(120*320+159)*3] < 242
        def pointer(*args):
            sp.run([binary.parent/"wm-bench","pointer",*map(str,args)],env=s.env,stdout=sp.DEVNULL,check=True)
        pointer("drag","left",140,120)
        pointer("move",205,120)
        s.pixels((240,120,255))
        pointer("move",140,120)
        pointer("button","left","up")
        assert after == s.pixels()
        patch(313,220,1,1,65)
        s.pixels((313,220,65))
        patch(181,91,5,4,0)
        final=s.pixels()
        assert final[(93*320+183)*3] < after[(93*320+183)*3]
        counts=[int(n) for e,n in s.finish() if e=="blur-tiles"]
        assert counts==[6,1], counts

def run(session, binary, line):
    cache_flow(session,binary,line)
    with session(config="window {\n blur = 20\n}\n") as s:
        image = s.path/"edge.ppm"
        image.write_bytes(b"P6\n320 1\n255\n"+bytes([0]*480+[255]*480))
        launch(s,binary,line,"-i",str(image),"-m","stretch")
        s.client(61,"glass-alpha")
        data=s.pixels((163,120,61),(300,120,61),(15,120,0))
        assert 50 < data[(120*320+159)*3] < 180
        s.finish()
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
            sigma = 10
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
    print(f"radius 20, Gaussian sigma 10: max {max(errors):.2f}, mean {mean(errors):.2f} levels")
