import os, re, signal, subprocess as sp, time
from pathlib import Path
def keyed(path):
    return {k:int(v.split()[0]) for k,v in (l.split(':',1) for l in path.read_text().splitlines() if ':' in l) if v.strip() and v.split()[0].isdigit()}
def snapshot(pid):
    p=Path('/proc')/str(pid)
    maps=set()
    for line in (p/'maps').read_text().splitlines():
        cols=line.split(None,5)
        if len(cols)==6 and cols[5].startswith('/') and re.search(r'\.so(?:\.\d+)*$',cols[5]):
            maps.add(os.path.realpath(cols[5]))
    status=keyed(p/'status')
    fields=(p/'stat').read_text().rsplit(')',1)[1].split()
    mem=keyed(p/'smaps_rollup')
    return dict(peak_rss=status['VmHWM'],rss=mem['Rss'],pss=mem['Pss'],ticks=sum(map(int,fields[11:13])),v=status['voluntary_ctxt_switches'],nv=status['nonvoluntary_ctxt_switches'],libs=len(maps),lib_bytes=sum(os.stat(x).st_size for x in maps),exe=os.readlink(p/'exe'),size=os.stat(p/'exe').st_size,**{k:v for k,v in keyed(p/'io').items() if k in ('read_bytes','write_bytes')})
def stop(p):
    for sig in [signal.SIGTERM,signal.SIGKILL]:
        try: os.killpg(p.pid,sig)
        except ProcessLookupError: pass
        try: p.wait(timeout=.5)
        except sp.TimeoutExpired: pass
        if sig==signal.SIGTERM: time.sleep(.02)
