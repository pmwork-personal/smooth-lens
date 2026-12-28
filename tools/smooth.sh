# Takes over the glass of Smooth Glass (compose, motion, shapes: MIT or Apache-2.0) as it is now: tools/smooth.sh <its folder>
cd "$(dirname "$0")/.."; S="$1"
for c in compose motion shapes; do mkdir -p third_party/smooth/$c/src; cp "$S"/crates/$c/src/* third_party/smooth/$c/src/; cp "$S"/crates/$c/LICENSE-* third_party/smooth/$c/; done
{ echo "# As in Smooth Glass, where this comes from."; cat "$S/rustfmt.toml"; } > third_party/smooth/rustfmt.toml
python - "$S" <<'PY'
import sys,tomllib
S=sys.argv[1]; w=tomllib.load(open(S+'/Cargo.toml','rb'))['workspace']; d=w['dependencies']; p=w['package']
for c in ('compose','motion','shapes'):
    m=tomllib.load(open(f'{S}/crates/{c}/Cargo.toml','rb')); o=f'# Written by tools/smooth.sh\n[package]\nname = "smooth-{c}"\nversion = "{p["version"]}"\nedition = "{p["edition"]}"\nlicense = "MIT OR Apache-2.0"\npublish = false\n\n[lib]\ndoctest = false\n\n[dependencies]\n'
    for n in m.get('dependencies',{}):
        if n.startswith('smooth-'): o+=f'{n} = {{ path = "../{n[7:]}" }}\n'
        elif n=='windows': o+='windows = { version = "0.62.2", features = ['+', '.join(f'"{x}"' for x in d[n]['features'])+'] }\n'
        else:
            v=d[n]; o+=f'{n} = '+(f'"{v.lstrip("=")}"' if isinstance(v,str) else '{ '+', '.join(f'{k} = '+(repr(x).replace("'",'"') if not isinstance(x,bool) else str(x).lower()) for k,x in v.items())+' }')+'\n'
    open(f'third_party/smooth/{c}/Cargo.toml','w',newline='\n').write(o)
PY
