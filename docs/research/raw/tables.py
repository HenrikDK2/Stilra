"""Generate Markdown tables from the retained raw data. Prints one named table."""
import collections,csv,json,math,statistics,sys
from pathlib import Path
r=Path(__file__).parent
base=r/'baseline'
new=r/'measurements'
names={'x11':'X','x11-noglx':'X−GLX','pixman':'P','gles':'G','smallvil':'S-sw','smallvil-gpu':'S-gpu'}
sizes={v[2]:int(v[1]) for v in list(csv.reader((r/'sizes.tsv').open(),delimiter='\t'))[1:]}
def read(path):return [json.loads(l) for l in path.read_text().splitlines()]
def series(a,prec=1):
    values=[f'{v:.{prec}f}' for v in (min(a),statistics.median(a),max(a))]
    return values[0] if len(set(values))==1 else '/'.join(values)
def q(a,p):return sorted(a)[math.ceil(len(a)*p)-1]
def row(*args):print('| '+' | '.join(map(str,args))+' |')
def head(*args):row(*args);row(*['---']*len(args))
t=sys.argv[1]
heads={
 'resource':['Stack','Process','strip-all B','mapped SOs / MiB','RSS MiB','PSS MiB','CPU ticks','voluntary CS','involuntary CS'],
 'startup':['Stack','Process','ready ms','read B','write B','openat calls (leader)','openat calls (tree)'],
 'total':['Stack, including terminal','idle PSS MiB','idle CPU %','paint CPU %','paint PSS MiB','paint read/write B'],
 'keys':['Stack','Endpoint','samples','min / median / max ms','p95 ms'],
 'floor':['Server','ELF B','shared files / MiB','idle RSS KiB','idle PSS KiB','connect ms','verified ready ms','read / write B','openat','idle ticks / voluntary / involuntary CS'],
 'sync':['Transport','samples','min / median / max µs','p99 µs','Rust alloc calls / 1,000 syncs'],
 'blit':['Operation','pairs','n','min / median / max ms','p99 ms','median GB/s','p50 / p99 of 8.33 ms'],
}
head(*heads[t])
for mode,label in names.items():
    nest=mode.startswith('smallvil')
    def records(s):return [x['processes'] for x in read(base/(mode+'.'+s))]
    idle=records('idle' if nest else 'settled')
    begin=records('ready' if nest else 'starts')
    trace=records('trace' if nest else 'opens')
    for role in idle[0]:
        rr=[o[role]['idle'] for o in idle]
        delta=[o[role]['delta'] for o in idle]
        if t=='resource':
            row(label,role,sizes[rr[0]['exe']],f"{rr[0]['libs']} / {rr[0]['lib_bytes']/2**20:.2f}",*[series([d[k]/1024 for d in rr],2) for k in ('rss','pss')],*[series([d[k] for d in delta],0) for k in ('ticks','v','nv')])
        if t=='startup':
            row(label,role,series([o[role]['ms'] for o in begin],2),*[series([o[role][k] for o in begin],0) for k in ('read_bytes','write_bytes')],series([o[role]['opens'] for o in trace],0),'—' if nest else series([o[role]['opens_tree'] for o in trace],0))
    def sums(rows,metric):
        return [sum(metric(v) for v in o.values()) for o in rows]
    if t=='total':
        def pss(o): return o['idle']['pss']/1024
        def cpu(o): return o['delta']['ticks']/o['dt']
        paint=[] if nest else records('paint')
        row(label,series(sums(idle,pss),2),series(sums(idle,cpu),2),series(sums(paint,cpu),2) if paint else '—',series(sums(paint,pss),2) if paint else '—', ' / '.join(series(sums(paint,lambda o:o['delta'][k]),0) for k in ('read_bytes','write_bytes')) if paint else '—')
    if t=='keys':
        for suffix,desc in [('keys','XGetImage pixel' if mode.startswith('x11') else 'foot damage request'),('pixels','outer output pixel')]:
            if (base/(mode+'.'+suffix)).exists():
                a=[ms for o in records(suffix) for ms in o['latency']]
                row(label,desc,len(a),series(a,3),f'{q(a,.95):.3f}')
if t in ('floor','sync'):
    for v in ('rust','system'):
        def load(k):return read(new/('wm-'+v+'.'+k))
        idle=load('idle'); starts=load('start'); b=idle[0]['idle']
        if t=='floor':
            row(v,b['size'],f"{b['libs']} / {b['lib_bytes']/2**20:.3f}",*[series([o['idle'][k] for o in idle],0) for k in ('rss','pss')],*[series([o[k] for o in starts],3) for k in ('connect_ms','ready_ms')],' / '.join(series([o['at_ready'][k] for o in starts],0) for k in ('read_bytes','write_bytes')),series([o['opens'] for o in load('trace')],0),' / '.join(series([o['delta'][k] for o in idle],0) for k in ('ticks','v','nv')))
        if t=='sync':
            a=[x/1000 for o in load('roundtrip') for x in o['sync_ns']]
            row(v,len(a),series(a,2),f'{q(a,.99):.2f}',series([o['rust_alloc_calls_per_1000'] for o in load('allocation')],0))
    if t=='sync':
        a=[x/1000 for o in read(new/'transport-control.jsonl') for x in o['sync_ns']]
        row('fixed reply',len(a),series(a,2),f'{q(a,.99):.2f}','—')
if t=='blit':
    groups=collections.defaultdict(list)
    for f in sorted(new.glob('blit-*.csv')):
        for o in csv.DictReader(f.open()):groups[(o['case'],o['slots'])].append(int(o['ns'])/1e6)
    for (name,slots),a in groups.items():
        med=statistics.median(a);tail=q(a,.99)
        size=5120*1440*4 if name=='frame' else 800*600*4
        row(name,slots,len(a),series(a,3),f'{tail:.3f}',f'{size/med/1e6:.1f}',f'{med*12:.1f}% / {tail*12:.1f}%')
