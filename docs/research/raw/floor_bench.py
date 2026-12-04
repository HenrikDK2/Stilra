"""Private AF_UNIX registry verification and measurements. Run in scratch."""
import json, os, socket, struct, subprocess as sp, sys, tempfile, time
from pathlib import Path
sys.dont_write_bytecode=True
from proc_sample import snapshot,stop
D=Path.cwd()
def words(*v): return struct.pack('='+str(len(v))+'I',*v)
def msg(obj,op,data): return words(obj,((len(data)+8)<<16)|op)+data
def exact(s,n):
    out=bytearray()
    while len(out)<n:
        b=s.recv(n-len(out))
        if not b: raise EOFError
        out.extend(b)
    return bytes(out)
def sync(s,extra=b'',cb=6):
    s.sendall(extra+msg(1,0,words(cb)))
    events=[]
    done=deleted=False
    while not (done and deleted):
        obj,h=struct.unpack('=II',exact(s,8))
        data=exact(s,(h>>16)-8)
        op=h&65535
        if obj==cb and op==0: done=True
        elif obj==1 and op==1 and data==words(cb): deleted=True
        else: events.append((obj,op,data))
    return events
def discover(s):
    discovered={}
    for obj,op,body in sync(s,msg(1,1,words(2)),3):
        assert obj==2 and op==0
        name,n=struct.unpack_from('=II',body)
        iface=body[8:8+n-1]
        version,=struct.unpack_from('=I',body,8+((n+3)&~3))
        discovered[iface]=(name,version)
    assert set(discovered)=={b'wl_compositor',b'wl_shm',b'xdg_wm_base'}
    binds=b''
    for i,(iface,(name,ver)) in enumerate(sorted(discovered.items())):
        dest=3+i
        if iface==b'wl_shm': shm=dest
        n=len(iface)+1
        args=words(name,n)+iface.ljust((n+3)&~3,b'\0')+words(min(ver,1),dest)
        binds+=msg(2,0,args)
    assert {data for obj,op,data in sync(s,binds) if obj==shm and op==0}=={words(0),words(1)}
def run(variant,trial,kind):
    with tempfile.TemporaryDirectory(dir=D) as tmp:
        env=dict(XDG_RUNTIME_DIR=tmp,HOME=tmp,PATH=os.environ['PATH'])
        exe=D/('wm-'+variant)
        trace=Path(tmp)/'opens'
        command=[exe] if kind!='trace' else ['strace','-D','-f','-qq','-e','trace=openat','-o',trace,exe]
        with tempfile.TemporaryFile(dir=tmp) as log:
            t=time.perf_counter_ns()
            p=sp.Popen(command,env=env,stderr=log,start_new_session=True)
            try:
                with socket.socket(socket.AF_UNIX) as s:
                    s.settimeout(4)
                    while True:
                        try: s.connect(tmp+'/wm-floor'); break
                        except (FileNotFoundError,ConnectionRefusedError):
                            if p.poll() is not None or time.perf_counter_ns()-t>3e9:
                                log.seek(0);raise RuntimeError(log.read())
                            time.sleep(.0001)
                    connected=(time.perf_counter_ns()-t)/1e6
                    discover(s)
                    ready=(time.perf_counter_ns()-t)/1e6
                    data=dict(variant=variant,trial=trial,kind=kind,connect_ms=connected,ready_ms=ready,at_ready=snapshot(p.pid))
                    if kind=='trace': data['opens']=trace.read_text().count('openat(')
                    if kind=='roundtrip':
                        for _ in range(50): sync(s)
                        ns=[]
                        for _ in range(500):
                            t0=time.perf_counter_ns(); sync(s); ns.append(time.perf_counter_ns()-t0)
                        data['sync_ns']=ns
                    if kind=='allocation':
                        for _ in range(10): sync(s)
                        # stderr writes follow flush. Allow the last iteration to be recorded.
                        time.sleep(.02); end=log.tell()
                        for _ in range(1000): sync(s)
                        time.sleep(.02)
                        log.seek(0);before=int(log.read(end).splitlines()[-1])
                        after=int(log.read().splitlines()[-1]);data['rust_alloc_calls_per_1000']=after-before
                if kind=='idle':
                    time.sleep(.25)
                    first=snapshot(p.pid);t0=time.monotonic();time.sleep(30)
                    last=snapshot(p.pid)
                    data.update(idle=last,dt=time.monotonic()-t0,delta={k:last[k]-first[k] for k in ('ticks','v','nv','read_bytes','write_bytes')})
                    if trial==0: (D/('wm-'+variant+'.maps')).write_text(Path(f'/proc/{p.pid}/maps').read_text())
                print(json.dumps(data),flush=True)
            finally: stop(p)
if __name__=='__main__':
    for i in range(int(sys.argv[3])): run(sys.argv[1],i,sys.argv[2])
