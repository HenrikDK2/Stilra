"""Private-display probes called by bench.py after terminal startup."""
import ctypes as C
import glob, os, re, subprocess as sp, time
from pathlib import Path
def wayland(env,log,tool):
    assert Path(env['XDG_RUNTIME_DIR']).resolve().is_relative_to('/tmp') and 'DISPLAY' not in env
    from datetime import datetime
    def timestamp(line):
        return datetime.strptime(line[1:16].decode(),'%H:%M:%S.%f')
    with open(log,'rb',buffering=0) as f:
        f.seek(0,2)
        args=[tool,'-s','300']+['-k','a','-s','150']*30
        import tempfile
        with tempfile.TemporaryFile(dir=env['XDG_RUNTIME_DIR']) as trace:
            sp.run(args,env=env,stderr=trace,check=True,timeout=12)
            trace.seek(0)
            injection=[timestamp(l) for l in trace if re.search(rb'zwp_virtual_keyboard_v1#\d+\.key\(.*?, 1\)',l)]
        lines=f.read().splitlines()
    samples=[]
    press=None
    for line in lines:
        if re.search(rb'wl_keyboard#\d+\.key\(.*?, 1\)',line):
            assert press is None
            press=timestamp(line)
        if press and re.search(rb'wl_surface#\d+\.damage_buffer\(\d+, \d+, \d{3,}, \d{3,}\)',line):
            assert injection[len(samples)] <= press <= timestamp(line)
            samples.append((timestamp(line)-injection[len(samples)]).total_seconds()*1000)
            press=None
    assert len(samples)==30, len(samples)
    return samples
def x11(env,tool):
    assert int(env['DISPLAY'][1:])>=1000 and Path(env['XAUTHORITY']).is_relative_to('/tmp')
    # Load Xlib after selecting the private cookie.
    os.environ['XAUTHORITY']=env['XAUTHORITY']
    x=C.CDLL(next(p for p in sorted(glob.glob('/nix/store/*-libx11-*/lib/libX11.so.6')) if Path(p).read_bytes()[4]==2),mode=C.RTLD_GLOBAL)
    ptr=C.c_void_p
    def fn(lib,name,ret,args):
        f=getattr(lib,name); f.restype=ret; f.argtypes=args; return f
    display=fn(x,'XOpenDisplay',ptr,[C.c_char_p])(env['DISPLAY'].encode())
    assert display
    grab=fn(x,'XGetImage',ptr,[ptr,C.c_ulong,C.c_int,C.c_int,C.c_uint,C.c_uint,C.c_ulong,C.c_int])
    get=fn(x,'XGetPixel',C.c_ulong,[ptr,C.c_int,C.c_int])
    destroy=fn(x,'XDestroyImage',C.c_int,[ptr])
    win=int(sp.check_output([tool,'search','--name','^de-eval$'],env=env).splitlines()[-1])
    sp.run([tool,'windowfocus','--sync',str(win)],env=env,check=True)
    def pixel():
        img=grab(display,win,30,30,1,1,2**64-1,2)
        assert img
        val=get(img,0,0); destroy(img); return val
    xt=C.CDLL(next(p for p in sorted(glob.glob('/nix/store/*-libxtst-*/lib/libXtst.so.6')) if Path(p).read_bytes()[4]==2))
    fake=fn(xt,'XTestFakeKeyEvent',C.c_int,[ptr,C.c_uint,C.c_int,C.c_ulong])
    flush=fn(x,'XFlush',C.c_int,[ptr])
    code=fn(x,'XKeysymToKeycode',C.c_uint,[ptr,C.c_ulong])(display,ord('a'))
    assert code
    samples=[]
    colors=set()
    for i in range(30):
        before=pixel()
        time.sleep(.15)
        assert pixel()==before
        t=time.perf_counter_ns()
        assert fake(display,code,1,0) and fake(display,code,0,0)
        flush(display)
        while time.perf_counter_ns()-t < 1e9:
            after=pixel()
            if after!=before: break
            time.sleep(.0001)
        else: raise RuntimeError('pixel did not change')
        samples.append((time.perf_counter_ns()-t)/1e6)
        colors.update((before,after))
    assert len(colors)==2
    fn(x,'XCloseDisplay',C.c_int,[ptr])(display)
    return samples

def output_pixels(env,tool,observer,host):
    import tempfile
    from datetime import datetime
    env=dict(env,WAYLAND_DISPLAY=host)
    assert Path(env['XDG_RUNTIME_DIR']).resolve().is_relative_to('/tmp')
    with tempfile.TemporaryFile(dir=env['XDG_RUNTIME_DIR']) as trace, tempfile.TemporaryFile(dir=env['XDG_RUNTIME_DIR']) as capture:
        p=sp.Popen([observer],env={k:v for k,v in env.items() if k!='WAYLAND_DEBUG'},stdout=capture)
        try:
            time.sleep(.5)
            args=[tool,'-s','300']+['-k','a','-s','150']*30
            sp.run(args,env=dict(env,WAYLAND_DEBUG='client'),stderr=trace,check=True,timeout=12)
            assert p.poll() is None
        finally:
            p.terminate(); p.wait(timeout=2)
        capture.seek(0)
        changes=[]
        last=None
        for line in capture:
            t,pixel=map(int,line.split())
            if last!=pixel:
                changes.append(((t%86_400_000_000_000)/1e6,pixel))
                last=pixel
        trace.seek(0)
        injection=[]
        for l in trace:
            if re.search(rb'zwp_virtual_keyboard_v1#\d+\.key\(.*?, 1\)',l):
                t=datetime.strptime(l[1:16].decode(),'%H:%M:%S.%f')
                injection.append(((t.hour*60+t.minute)*60+t.second)*1000+t.microsecond/1000)
        assert len(changes)==31 and len(set(p for _,p in changes))==2,(len(changes),changes[:4])
        assert len(injection)==30
        result=[after-before for (after,_),before in zip(changes[1:],injection)]
        assert all(0<=ms<150 for ms in result)
        return result
