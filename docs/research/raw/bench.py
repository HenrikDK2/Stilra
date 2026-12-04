"""Run from scratch directory. Output JSON lines, paths from nix build."""
import json, os, re, secrets, shutil, signal, stat, subprocess as sp, sys, tempfile, time
from pathlib import Path
from contextlib import ExitStack
D=Path.cwd()
mode=sys.argv[1]
wide=bool(os.getenv('WIDE'))
bins={p.name.split('-',1)[1]:p for p in map(Path,(D/'paths').read_text().splitlines())}
def binary(name):
    for p in list(bins.values())+list(map(Path,(D/'xpaths').read_text().splitlines())):
        if (p/'bin'/name).exists(): return str(p/'bin'/name)
    return shutil.which(name)
sys.dont_write_bytecode=True
from proc_sample import snapshot,stop
def run(i,duration,trace):
    with ExitStack() as stack:
        r=Path(stack.enter_context(tempfile.TemporaryDirectory(dir=D)))
        env={k:v for k,v in os.environ.items() if k in ('PATH','LANG','FONTCONFIG_FILE','XKB_CONFIG_ROOT','XDG_DATA_DIRS','LOCALE_ARCHIVE','NIXOS_OZONE_WL')}
        env.update(HOME=str(D/'private'),TMPDIR=str(r),XDG_RUNTIME_DIR=str(r),XDG_CACHE_HOME=str(D/'private/cache'),DBUS_SESSION_BUS_ADDRESS='unix:path='+str(r/'no-bus'),WLR_BACKENDS='headless',WLR_HEADLESS_OUTPUTS='1',WLR_RENDERER='gles2' if mode in ('gles','smallvil-gpu') else 'pixman',WLR_RENDER_DRM_DEVICE='/dev/dri/renderD128')
        Path(env['HOME']).mkdir(exist_ok=True)
        log=stack.enter_context(open(D/(mode+'.log'),'ab',buffering=0))
        def probe(*args):
            q=sp.run(args,env=env,stdout=sp.PIPE,stderr=sp.DEVNULL,timeout=3)
            return q.stdout if q.returncode==0 else b''
        def wait(fn):
            deadline=time.monotonic()+8
            while time.monotonic()<deadline:
                val=fn()
                if val: return val
                time.sleep(.001)
            raise RuntimeError('readiness timeout '+mode)
        def start(role,args):
            args=list(map(str,args))
            if trace: args=['strace','-D','-ff','-qq','-e','trace=openat','-o',str(r/role),*args]
            t=time.perf_counter_ns()
            p=sp.Popen(args,env=env,stdout=log,stderr=log,start_new_session=True)
            stack.callback(stop,p)
            pid=p.pid
            return pid,t
        out={}
        def ready(role,pair,fn):
            pid,t=pair
            wait(fn)
            ms=(time.perf_counter_ns()-t)/1e6
            out[role]=dict(pid=pid,ms=ms,**snapshot(pid))
            if trace:
                txt=(r/(role+'.'+str(pid))).read_text()
                out[role]['opens']=txt.count('openat(')
                out[role]['opens_tree']=sum(x.read_text().count('openat(') for x in r.glob(role+'.*'))
        term=binary('foot')
        sleep=shutil.which('sleep')
        child=[sys.executable,str(Path(__file__).with_name('paint.py'))] if os.getenv('PAINT') else [sleep,'300']
        if os.getenv('LATENCY') or os.getenv('PIXELS'): child=[sys.executable,str(Path(__file__).with_name('reply.py'))]
        if mode.startswith('x11'):
            num=secrets.randbelow(40000)+1000
            assert not Path(f'/tmp/.X11-unix/X{num}').exists() and not Path(f'/tmp/.X{num}-lock').exists()
            env.update(DISPLAY=f':{num}',XAUTHORITY=str(r/'auth'))
            sp.run(['xauth','add',env['DISPLAY'],'.',secrets.token_hex(16)],env=env,stderr=sp.DEVNULL,check=True)
            ready('Xvfb',start('Xvfb',['Xvfb',env['DISPLAY'],'-auth',env['XAUTHORITY'],'-screen','0','5120x1440x24' if wide else '1280x720x24','-nolisten','tcp','-noreset',*(['-extension','GLX'] if mode=='x11-noglx' else [])]),lambda:probe('xprop','-root'))
            ready('wm',start('wm',[D/'target/release/examples/simple_window_manager']),lambda:b'SubstructureRedirect' in probe(binary('xwininfo'),'-root','-events'))
            ready('xterm',start('xterm',['xterm',*(['+bc'] if os.getenv('LATENCY') else []),'-title','de-eval',*(['-geometry','840x105' if wide else '180x50'] if os.getenv('PAINT') else []),'-e',*child]),lambda:b'de-eval' in probe(binary('xwininfo'),'-root','-tree'))
        else:
            def sockets():
                return sorted(x.name for x in r.glob('wayland-*') if stat.S_ISSOCK(x.stat().st_mode))
            def wl_probe(old):
                for n in set(sockets())-set(old):
                    e=env.copy(); e['WAYLAND_DISPLAY']=n
                    q=sp.run([binary('wayland-info')],env=e,stdout=sp.PIPE,stderr=sp.DEVNULL,timeout=3)
                    if q.returncode==0:
                        if os.getenv('GLOBALS'): (D/(mode+'-'+n+'.globals')).write_bytes(q.stdout)
                        return n
            ready('cage',start('cage',[binary('cage'),'--',sleep,'300']),lambda:wl_probe([]))
            host=sockets()[0]
            env['WAYLAND_DISPLAY']=host
            if wide:
                randr=str(Path((D/'randr.path').read_text().strip())/'bin/wlr-randr')
                sp.run([randr,'--output','HEADLESS-1','--custom-mode','5120x1440@120Hz'],env=env,check=True)
                info=probe(binary('wayland-info'))
                assert re.search(rb'width: 5120 px, height: 1440 px, refresh: 120.000 Hz',info)
            if mode.startswith('smallvil'):
                old=sockets()
                env['LD_LIBRARY_PATH']=':'.join(str(sorted(Path('/nix/store').glob('*-'+pkg+'-[0-9]*/lib/'+lib))[-1].parent) for pkg,lib in [('libglvnd','libEGL.so.1'),('wayland','libwayland-client.so.0'),('libxkbcommon','libxkbcommon.so.0')])+':/run/opengl-driver/lib'
                ready('smallvil',start('smallvil',[D/'target/release/smallvil','-c',shutil.which('true')]),lambda:wl_probe(old))
                env['WAYLAND_DISPLAY']=(set(sockets())-set(old)).pop()
                env.pop('LD_LIBRARY_PATH')
            if os.getenv('LATENCY'): env['WAYLAND_DEBUG']='client'
            pair=start('foot',[term,'-o','workers=1',*(['-o','initial-window-size-pixels=5000x1350'] if wide else []),*child])
            ready('foot',pair,lambda:Path(f'/proc/{pair[0]}/task/{pair[0]}/children').read_text().strip())
        if os.getenv('VERIFY'):
            time.sleep(.5)
            if mode.startswith('x11'):
                print(probe(binary('xwininfo'),'-root','-tree').decode(),file=sys.stderr)
            else:
                grim=str(Path((D/'grim.path').read_text().strip())/'bin/grim')
                sp.run([grim,'-t','ppm',str(D/(mode+'.ppm'))],env=dict(env,WAYLAND_DISPLAY=host),check=True)
        if os.getenv('LATENCY'):
            from latency import x11,wayland
            time.sleep(.6)
            samples=x11(env,binary('xdotool')) if mode.startswith('x11') else wayland(env,log.name,str(Path((D/'wtype.path').read_text().strip())/'bin/wtype'))
            out['latency']=samples
        if os.getenv('PIXELS'):
            from latency import output_pixels
            if mode.startswith('smallvil'):
                env['FOCUS_NESTED']='1'
            time.sleep(.6)
            out['latency']=output_pixels(env,str(Path((D/'wtype.path').read_text().strip())/'bin/wtype'),D/'pixel',host)
        if os.getenv('PERF'):
            time.sleep(2)
            perf=str(Path((D/'perf.path').read_text().strip())/'bin/perf')
            tasks=[]
            for role,v in out.items():
                target=D/(mode+'-'+role+'.perf')
                command=[perf,'stat','-x,','-o',str(target),'-e','task-clock,context-switches','-p',str(v['pid']),'--',sleep,'30']
                proc=sp.Popen(command,env=env,start_new_session=True)
                stack.callback(stop,proc)
                tasks.append(proc)
            for proc in tasks: proc.wait(timeout=35)
        if duration:
            time.sleep(2)
            a={k:snapshot(v['pid']) for k,v in out.items()}
            t=time.monotonic(); time.sleep(duration)
            for k,v in out.items():
                b=snapshot(v['pid'])
                if i==0:
                    (D/(mode+'-'+k+('-wide' if wide else '')+('-paint' if os.getenv('PAINT') else '')+'.maps')).write_text(Path(f'/proc/{v["pid"]}/maps').read_text())
                v.update(idle=b,dt=time.monotonic()-t,delta={j:b[j]-a[k][j] for j in ('ticks','v','nv','read_bytes','write_bytes')})
        print(json.dumps(dict(mode=mode,wide=wide,i=i,trace=trace,processes=out)),flush=True)
for i in range(int(sys.argv[2])): run(i,float(sys.argv[3]),len(sys.argv)>4)
