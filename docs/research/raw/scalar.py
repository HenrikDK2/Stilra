"""Steady-state scalar request allocations with a matched sync-only control."""
import os, struct, json, socket, subprocess, sys, tempfile, time
from pathlib import Path
sys.dont_write_bytecode=True
from floor_bench import discover, msg, sync, words
for mode in ('rust','system'):
    for trial in range(3):
        with tempfile.TemporaryDirectory(dir=Path.cwd()) as root, tempfile.TemporaryFile(dir=Path.cwd()) as alloc:
            env={'XDG_RUNTIME_DIR':root}
            tap=Path(root)/'counts'
            if os.getenv('TAP'):
                tap.write_bytes(bytes(24))
                env.update(ALLOC_TAP=str(tap),LD_PRELOAD=str(Path.cwd()/'alloc-tap.so'))
            p=subprocess.Popen([Path.cwd()/('scalar-'+mode)],env=env,stderr=alloc)
            try:
                with socket.socket(socket.AF_UNIX) as s:
                    s.settimeout(4)
                    for _ in range(1000):
                        try: s.connect(root+'/wm-floor');break
                        except FileNotFoundError: time.sleep(.0001)
                    discover(s)
                    sync(s,msg(3,1,words(6)),cb=7) # wl_compositor.create_region
                    add=msg(6,1,words(0,0,800,600))
                    sync(s,add*100,cb=7)
                    def current():
                        time.sleep(.02)
                        if os.getenv('TAP'):
                            return sum(struct.unpack('=3Q',tap.read_bytes()))
                        with open('/proc/self/fd/'+str(alloc.fileno()),'rb') as f:
                            return int(f.read().splitlines()[-1])
                    before=current()
                    for _ in range(100): sync(s,cb=7)
                    mid=current()
                    for _ in range(100): sync(s,add*100,cb=7)
                    end=current()
                    print(json.dumps(dict(mode=mode,trial=trial,requests=10000,control=mid-before,with_scalar=end-mid)))
            finally:
                p.terminate();p.wait(timeout=2)
