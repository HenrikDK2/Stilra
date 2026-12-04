set -eu
raw=$(cd "$(dirname "$0")" && pwd)
cd "$1"
nix build --no-link --print-out-paths nixpkgs#wlr-protocols nixpkgs#wayland.dev nixpkgs#wayland-scanner >capture-paths
xml=$(rg --files "$(rg wlr-protocols capture-paths)" | rg '/wlr-screencopy-unstable-v1.xml$')
scanner=$(rg wayland-scanner capture-paths)/bin/wayland-scanner
"$scanner" client-header "$xml" capture.h
"$scanner" private-code "$xml" capture.c
ptr=$(dirname "$xml")/wlr-virtual-pointer-unstable-v1.xml
"$scanner" client-header "$ptr" pointer.h
"$scanner" private-code "$ptr" pointer.c
dev=$(rg 'wayland-.*-dev$' capture-paths)
lib=$(sed -n 's/^prefix=//p' "$dev/lib/pkgconfig/wayland-client.pc")/lib
nix shell nixpkgs#gcc -c cc -O2 -Wall -I. -I"$dev/include" "$raw/pixel.c" capture.c pointer.c -L"$lib" -Wl,-rpath,"$lib" -lwayland-client -o pixel
