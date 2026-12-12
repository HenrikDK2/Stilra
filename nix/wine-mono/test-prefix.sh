#!/usr/bin/env bash
# Filesystem-only tests for the built helper, with no Wine processes.
set -euo pipefail
tool=$1
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
pfx="$work/app prefix"
runner="$work/test runner"
source_mono="$runner/files/share/wine/mono/wine-mono-11.3.0"
parent="$pfx/drive_c/windows/mono"
local_mono="$parent/mono-2.0"
dll=libmono-2.0-x86_64.dll
reject() { if "$tool" "$@"; then echo "Unexpected success" >&2; exit 1; fi; }

mkdir -p "$pfx/drive_c/windows/system32" "$source_mono"/{bin,etc,lib}
touch "$pfx/system.reg" "$source_mono/bin/libmono-2.0-x86.dll"
echo stock >"$source_mono/bin/$dll"
reject install "$pfx" "$runner"
test ! -e "$local_mono"
mkdir "$source_mono/support"
"$tool" install "$pfx" "$runner"
cmp "$(dirname "$tool")/$dll" "$local_mono/bin/$dll"
test "$(<"$source_mono/bin/$dll")" = stock
reject install "$pfx" "$runner"
echo changed >"$local_mono/bin/$dll"
reject undo "$pfx"
test -f "$local_mono/bin/$dll"
cp "$(dirname "$tool")/$dll" "$local_mono/bin/$dll"
"$tool" undo "$pfx"
test ! -e "$local_mono"
reject undo "$pfx"
ln -s "$source_mono" "$local_mono"
reject install "$pfx" "$runner"
reject undo "$pfx"
test -L "$local_mono"
