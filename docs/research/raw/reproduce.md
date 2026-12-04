# Reproduction on the measured host

Use Bash in a new scratch directory. Keep both build trees outside the desktop project's Cargo workspace. The supplied sources and lockfiles are measurement fixtures. The system nixpkgs registry resolved to `478c8314389ef60a6286b825d8ab363ab62f73bd`. On a different checkout, substitute that nixpkgs revision for the `nixpkgs` registry alias in the commands and scripts. Host tools include Python 3, strace 7.3, Xvfb 21.1.25, xprop, xauth, xterm 412, GNU binutils 2.46 and taskset. The project fixture builds against glibc on Linux x86_64.

```bash
raw=/home/henrik/Documents/DE/docs/research/raw
scratch=$(mktemp -d /tmp/de-eval.XXXXXX)
cd "$scratch"
nix shell nixpkgs#{cargo,rustc,gcc,pkg-config,wayland} -c bash "$raw/floor-build.sh" "$scratch"
nix shell nixpkgs#{cargo,rustc} -c bash "$raw/trees.sh" "$scratch"
nix shell nixpkgs#{cargo,rustc} -c bash "$raw/side-trees.sh" "$scratch"
for v in rust system; do
    for spec in 'start 12' 'trace 3' 'roundtrip 3' 'idle 3'; do
        read -r kind repetitions <<<"$spec"
        python3 "$raw/floor_bench.py" "$v" "$kind" "$repetitions" >"wm-$v.$kind"
    done
    python3 "$raw/floor_bench.py" "alloc-$v" allocation 3 >"wm-$v.allocation"
done
cp -r floor scalar
(cd scalar && patch -p1 < "$raw/scalar.patch")
export CARGO_HOME="$scratch/cargo-home" CARGO_TARGET_DIR="$scratch/floor-target"
export PKG_CONFIG_PATH=$(dirname "$(ls /nix/store/*-wayland-*-dev/lib/pkgconfig/wayland-server.pc | tail -1)")
for v in rust system; do
    feat=count-alloc
    if [ "$v" = system ]; then feat=count-alloc,system; fi
    nix shell nixpkgs#{cargo,rustc,gcc,pkg-config,wayland} -c cargo build --manifest-path scalar/Cargo.toml --release --locked --features "$feat"
    cp "$CARGO_TARGET_DIR/release/wm" "scalar-$v"
done
python3 "$raw/scalar.py" >scalar.jsonl
nix shell nixpkgs#gcc -c cc -O2 -Wall -fPIC -shared "$raw/alloc_tap.c" -o alloc-tap.so
TAP=1 python3 "$raw/scalar.py" >scalar-tap.jsonl
nix shell nixpkgs#rustc nixpkgs#gcc -c rustc "$raw/transport_control.rs" -O --edition 2024 -C lto=fat -C codegen-units=1 -C panic=abort -C strip=symbols -o transport-control
python3 "$raw/control.py" >transport-control.jsonl
nix shell nixpkgs#rustc nixpkgs#gcc -c rustc "$raw/blit.rs" -O -C lto=fat -C codegen-units=1 -C panic=abort -C strip=symbols -C target-cpu=native -o blit
for i in 1 2 3; do taskset -c 4 ./blit >"blit-$i.csv"; done
mkdir -p lexer/src
cp "$raw/lexer-manifest.toml" lexer/Cargo.toml
cp "$raw/lexer.lock" lexer/Cargo.lock
cp "$raw/unsafe_scan.rs" lexer/src/main.rs
CARGO_TARGET_DIR="$scratch/lexer/target" nix shell nixpkgs#{cargo,rustc,gcc} -c cargo build --locked --release --manifest-path lexer/Cargo.toml
python3 "$raw/audit.py" >crate-audit.tsv
```

The following commands document the historical baseline. The scope change ended collection of new baseline runs. The nested measurements in the report use the completed earlier batch. They used the same harness and arguments.

```bash
cd "$scratch"
git clone https://github.com/Smithay/smithay
git -C smithay checkout --detach 57e69728632a5bff49a1f278d5fc1559e847e57e
cp "$raw/smallvil.Cargo.lock" smithay/Cargo.lock
# On the measured host the unpacked x11rb crate was already in the store.
# This archive supplies the same published source on a fresh machine.
curl -fLsS https://static.crates.io/crates/x11rb/x11rb-0.14.0.crate -o x11rb.crate
echo '5a8885a854a8bfdf87a301e53e41b17c5f8f33639903131338b997b1eb614f44  x11rb.crate' | sha256sum -c
mkdir x11rb
tar -xzf x11rb.crate --strip-components=1 -C x11rb
bash "$raw/compile.sh" "$scratch"
nix build --no-link --print-out-paths nixpkgs#{cage,foot,dwm,wayland-utils} >paths
nix build --no-link --print-out-paths nixpkgs#{xwininfo,xdotool} >xpaths
nix build --no-link --print-out-paths nixpkgs#wtype >wtype.path
nix build --no-link --print-out-paths nixpkgs#grim >grim.path
nix build --no-link --print-out-paths 'nixpkgs#wlr-randr^out' >randr.path
bash "$raw/capture-build.sh" "$scratch"
# Each invocation starts and reaps its own private display and clients.
python3 "$raw/bench.py" x11 10 0          # startup
python3 "$raw/bench.py" x11 3 0 trace    # separate strace runs
python3 "$raw/bench.py" x11 3 30         # idle
PAINT=1 python3 "$raw/bench.py" x11 3 10 # terminal output
PYTHONDONTWRITEBYTECODE=1 LATENCY=1 python3 "$raw/bench.py" x11 3 0
PYTHONDONTWRITEBYTECODE=1 PIXELS=1 python3 "$raw/bench.py" gles 3 0
```

The mode names are `x11`, `x11-noglx`, `pixman`, `gles`, `smallvil` and `smallvil-gpu`. See the table captions for the modes run in each experiment. `GLOBALS=1` saves the Wayland registry and output modes in scratch. The single wide trial used `WIDE=1 PAINT=1 python3 "$raw/bench.py" pixman 1 1`. Baseline logs are renderer and registry extracts. Raw trial records are JSON Lines with bytes, KiB, ticks and milliseconds. Where two batches exist, the report uses `.settled/.opens/.starts` for X and Cage and `.idle/.trace/.ready` for smallvil. Scratch-only screenshots, full tracing logs, Cargo targets and binaries are outside the deliverables.

`python3 "$raw/tables.py" resource` regenerates the resource table from the retained data. Other selectors are `startup`, `total`, `keys`, `floor`, `sync` and `blit`.
