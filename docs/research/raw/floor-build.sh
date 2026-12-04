set -eu
raw=$(cd "$(dirname "$0")" && pwd)
cd "$1"
cp -r "$raw/floor" floor
cd floor
export CARGO_HOME="$1/cargo-home" CARGO_TARGET_DIR="$1/floor-target"
export PKG_CONFIG_PATH=$(dirname "$(ls /nix/store/*-wayland-*-dev/lib/pkgconfig/wayland-server.pc |tail -1)")
for variant in rust system alloc-rust alloc-system; do
    case "$variant" in
        rust) feat='' ;;
        system) feat=system ;;
        alloc-rust) feat=count-alloc ;;
        alloc-system) feat=system,count-alloc ;;
    esac
    cargo build --release --locked --features "$feat"
    cp "$CARGO_TARGET_DIR/release/wm" "$1/wm-$variant"
done
