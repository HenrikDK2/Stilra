import os, socket, subprocess, sys, tempfile, time, json
from pathlib import Path
sys.dont_write_bytecode=True
from floor_bench import sync
for trial in range(3):
    with tempfile.TemporaryDirectory(dir=Path.cwd()) as root:
        exe=Path.cwd()/'transport-control'
        p=subprocess.Popen([exe],env={'XDG_RUNTIME_DIR':root})
        try:
            with socket.socket(socket.AF_UNIX) as s:
                s.settimeout(3)
                for _ in range(1000):
                    try: s.connect(root+'/control');break
                    except FileNotFoundError: time.sleep(.0001)
                for _ in range(50): sync(s)
                a=[]
                for _ in range(500):
                    t=time.perf_counter_ns();sync(s);a.append(time.perf_counter_ns()-t)
                print(json.dumps(dict(trial=trial,sync_ns=a,size=exe.stat().st_size)))
        finally:
            p.terminate();p.wait(timeout=2)
