set -eu
cd "$1"
export CARGO_HOME="$PWD/cargo-home"
for side in client protocol-server; do
    for defaults in on off; do
        dir="$side-$defaults"
        mkdir -p "$dir/src"
        cp floor/Cargo.lock "$dir/"
        echo 'fn main() {}' >"$dir/src/main.rs"
        if [ "$side" = client ]; then api=client; else api=server; fi
        cat > "$dir/Cargo.toml" <<MANIFEST
[package]
name="wm"
version="0.0.0"
edition="2024"
[dependencies]
wayland-$api = { version = "=0.31.$([ "$api" = client ] && echo 15 || echo 14)" }
wayland-protocols = { version = "=0.32.13", features = ["$api"] }
wayland-protocols-misc = { version = "=0.3.12", features = ["$api"] }
MANIFEST
        if [ "$defaults" = off ]; then sed -i 's/{ version =/{ default-features = false, version =/' "$dir/Cargo.toml"; fi
        for backend in rust system; do
            feat=()
            if [ "$backend" = system ]; then feat=(--features "wayland-$api/system"); fi
            tree=(cargo tree --offline --manifest-path "$dir/Cargo.toml" --target x86_64-unknown-linux-gnu -e normal,build "${feat[@]}")
            "${tree[@]}" --charset ascii >"audit-trees/$side-$backend-$defaults.tree"
            "${tree[@]}" --prefix none --format '{p}' | sed 's/ (\*)$//' |sort -u >"audit-trees/$side-$backend-$defaults.packages"
        done
    done
done
