set -eu
cd "$1"
export CARGO_HOME=$PWD/cargo-home CARGO_TARGET_DIR=$PWD/target
export CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 CARGO_PROFILE_RELEASE_PANIC=abort CARGO_PROFILE_RELEASE_STRIP=symbols
[ -d x11rb ] || cp -r /nix/store/*-x11rb-0.14.0 ./x11rb
chmod -R u+w x11rb
cargo build --manifest-path x11rb/Cargo.toml --release --example simple_window_manager --locked >xbuild.log 2>&1 &
job=$!
[ -f smithay/Cargo.lock ] || cargo generate-lockfile --manifest-path smithay/Cargo.toml
cargo build --manifest-path smithay/Cargo.toml -p smallvil --release --locked >sbuild.log 2>&1
wait "$job"
