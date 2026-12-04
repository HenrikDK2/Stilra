set -eu
raw=$(cd "$(dirname "$0")" && pwd)
cd "$1"
export CARGO_HOME="$PWD/cargo-home"
mkdir -p audit-trees
for defaults in on off; do
    mkdir -p "audit-$defaults/src"
    cp floor/{Cargo.lock,Cargo.toml} "audit-$defaults/"
    cp floor/src/main.rs "audit-$defaults/src/"
    if [ "$defaults" = off ]; then
        sed -i 's/^wayland-server = "\(.*\)"/wayland-server = { version = "\1", default-features = false }/;s/{ version = "\([^"]*\)", \(features\|optional\)/{ version = "\1", default-features = false, \2/' "audit-$defaults/Cargo.toml"
    fi
    for variant in server-rust server-system nested-rust nested-system; do
        case "$variant" in
            server-rust) feat='' ;;
            server-system) feat=system ;;
            nested-rust) feat=nested ;;
            nested-system) feat=nested,system ;;
        esac
        args=(--manifest-path "audit-$defaults/Cargo.toml" --locked --features "$feat")
        tree=(cargo tree "${args[@]}" --target x86_64-unknown-linux-gnu -e normal,build)
        "${tree[@]}" --charset ascii >"audit-trees/$variant-$defaults.tree"
        "${tree[@]}" --prefix none --format '{p}' | sed 's/ (\*)$//' | sort -u >"audit-trees/$variant-$defaults.packages"
        cargo metadata "${args[@]}" --filter-platform x86_64-unknown-linux-gnu --format-version 1 >"audit-trees/$variant-$defaults.metadata"
    done
done
