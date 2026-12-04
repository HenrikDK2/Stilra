"""Count token-bearing source files in each *resolved* Linux build graph."""
from pathlib import Path
import json,subprocess
d=Path.cwd()
graphs={}
for tree in sorted((d/'audit-trees').glob('*-on.packages')):
    graphs[tree.stem.split('-on')[0]]={l.split()[0] for l in tree.read_text().splitlines()}-{'wm'}
meta=json.loads((d/'audit-trees/nested-system-on.metadata').read_text())
print('package\tserver-rust\tserver-system\tnested-rust\tnested-system\tunsafe tokens under src/ or build.rs\tunsafe tokens elsewhere\tfirst code example')
for pkg in sorted(meta['packages'],key=lambda p:p['name']):
    name=pkg['name']
    if not any(name in g for g in graphs.values()): continue
    root=Path(pkg['manifest_path']).parent
    files=list(root.rglob('*.rs'))
    lines=subprocess.check_output([d/'lexer/target/release/eval-lex'],input=''.join(str(f)+'\n' for f in files),text=True)
    a=b=0
    first=None
    for line in lines.splitlines():
        count,path=line.split('\t',1); rel=Path(path).relative_to(root)
        if rel.parts[0]=='src' or rel.name=='build.rs':
            a+=int(count)
            if first is None: first=str(rel)
        else: b+=int(count)
    print(name+'@'+pkg['version'],*(int(name in graphs[g]) for g in ('server-rust','server-system','nested-rust','nested-system')),a,b,first or '-',sep='\t')
