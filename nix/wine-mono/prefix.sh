#!/usr/bin/env bash
# Use only the selected app's prefix. Leave all runner and launcher files untouched.
set -euo pipefail

fail() { printf '%s\n' "$*" >&2; exit 1; }

case "${1-}:$#" in
    install:3|undo:2) ;;
    *) fail "Usage: wine-mono-prefix install PREFIX RUNNER | wine-mono-prefix undo PREFIX" ;;
esac
prefix=$(realpath -e -- "$2")
windows="$prefix/drive_c/windows"
parent="$windows/mono"
local_mono="$parent/mono-2.0"
marker=.stilra-mono-sha256
dll=libmono-2.0-x86_64.dll
[[ -f "$prefix/system.reg" && -d "$windows/system32" ]] || fail "Choose the Wine prefix containing drive_c and system.reg."
for path in "$prefix/drive_c" "$windows" "$parent" "$local_mono"; do
    [[ ! -L "$path" ]] || fail "Refusing symbolic link: $path"
done

if [[ $1 == undo ]]; then
    [[ -f "$local_mono/$marker" ]] || fail "No private runtime installed by this helper."
    hash=$(sha256sum -- "$local_mono/bin/$dll")
    [[ ${hash%% *} == "$(<"$local_mono/$marker")" ]] || fail "Runtime changed. Leaving it in place."
    backup=$(mktemp -d "$parent/disabled-XXXXXXXX")
    mv -T -- "$local_mono" "$backup/mono-2.0"
    printf 'Disabled private Wine Mono. Backup: %s\n' "$backup"
    exit 0
fi

[[ ! -e "$local_mono" ]] || fail "Refusing to overwrite $local_mono"
runtime=$(realpath -e -- "$3/files/share/wine/mono/wine-mono-11.3.0")
[[ -f "$runtime/bin/$dll" ]] || fail "Choose a runner with Wine Mono 11.3.0."
built=$(dirname -- "$(realpath -e -- "$0")")/$dll
mkdir -p -- "$parent"
stage=$(mktemp -d "$parent/staging-XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
mkdir "$stage/bin"
cp -a -- "$runtime"/{etc,lib,support} "$stage/"
cp -- "$runtime/bin/libmono-2.0-x86.dll" "$stage/bin/"
cp -- "$built" "$stage/bin/$dll"
hash=$(sha256sum -- "$stage/bin/$dll")
printf '%s\n' "${hash%% *}" >"$stage/$marker"
mv -nT -- "$stage" "$local_mono"
[[ ! -e "$stage" ]] || fail "A runtime appeared during installation. Leaving it in place."
trap - EXIT
printf 'Enabled private Wine Mono at %s\n' "$local_mono"
