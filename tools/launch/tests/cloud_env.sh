#!/usr/bin/env bash
# Worktree identity prevents path-embedded artifact reuse; aliases share one identity.
set -euo pipefail
source_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
fixture=$(mktemp -d)
trap 'rm -rf -- "$fixture"' EXIT
export STILRA_CLOUD_CACHE="$fixture/shared cache" STILRA_CLOUD_TOOLS="$fixture/no-tools"
unset CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR CARGO_BUILD_BUILD_DIR WM_COLD_TARGET

for tree in first 'second tree'; do
    mkdir -p "$fixture/$tree"/{tools/scripts/dev,nix,.cargo}
    for path in tools/scripts/dev/cloud-env tools/scripts/dev/mold-linker nix/rust-toolchain.toml .cargo/config.toml Cargo.lock; do
        cp "$source_root/$path" "$fixture/$tree/$path"
    done
    ln -s "$source_root/tools/launch/tests/fixtures/cloud-packages-check.sh" \
        "$fixture/$tree/tools/scripts/dev/cloud-packages"
done
ln -s "$fixture/first" "$fixture/first alias"

build_dir() (
    local original=$PWD
    source "$1/tools/scripts/dev/cloud-env"
    [[ $PWD = "$original" ]]
    [[ -z ${CARGO_TARGET_DIR:-}${CARGO_BUILD_TARGET_DIR:-} ]]
    printf '%s' "${CARGO_BUILD_BUILD_DIR:-}"
)

first=$(build_dir "$fixture/first")
[[ $first = "$STILRA_CLOUD_CACHE"/build-* ]]
[[ $(build_dir "$fixture/first alias") = "$first" ]]
second=$(build_dir "$fixture/second tree")
[[ $second != "$first" ]]
touch "$fixture/second tree/unrelated.rs"
[[ $(build_dir "$fixture/second tree") = "$second" ]]

for path in nix/rust-toolchain.toml Cargo.lock .cargo/config.toml tools/scripts/dev/mold-linker; do
    printf '\n# changed input\n' >>"$fixture/second tree/$path"
    [[ $(build_dir "$fixture/second tree") != "$second" ]]
    cp "$fixture/first/$path" "$fixture/second tree/$path"
done

for variable in CARGO_TARGET_DIR CARGO_BUILD_TARGET_DIR CARGO_BUILD_BUILD_DIR WM_COLD_TARGET; do
    actual=$(env "$variable=private" bash -c '
        source "$1/tools/scripts/dev/cloud-env"
        printf "%s" "${CARGO_BUILD_BUILD_DIR:-}"
    ' bash "$fixture/first")
    if [[ $variable = CARGO_BUILD_BUILD_DIR ]]; then
        [[ $actual = private ]]
    else
        [[ -z $actual ]]
    fi
done

# Native installation and the recipe compatibility job share the reviewed version.
(
    source "$fixture/first/tools/scripts/dev/cloud-env"
    grep -Fq "just/releases/download/$just_version/just-$just_version-" \
        "$source_root/.github/workflows/agent-policy.yml"
)
