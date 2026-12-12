#!/usr/bin/env bash
# Sourced by default.nix in the unpacked Wine Mono release.
set -e
: "${out:?Nix build output is required}"
src=$PWD/mono
cd "$src"
patch --batch -l -p1 < "$1"
NOCONFIGURE=yes ./autogen.sh
mkdir ../cross
cd ../cross
# Match mono.make's 64-bit DLL target. No Mono class libraries or installer.
triplet=x86_64-w64-mingw32
CFLAGS="-O1 -g0" CXXFLAGS="-O1 -g0" "$src/configure" \
    --prefix="$PWD/prefix" --build="$("$src/config.guess")" \
    --host="$triplet" --target="$triplet" --with-tls=none \
    --disable-mcs-build --disable-nls --enable-win32-dllmain=yes \
    --with-libgc-threads=win32 PKG_CONFIG=false mono_cv_clang=no \
    --disable-boehm mono_feature_disable_cleanup=yes
sed -i 's/-lgcc_s//' libtool
export WINEPREFIX=/dev/null
for dir in culture zlib eglib utils sgen metadata; do
    make -j"${NIX_BUILD_CORES:-3}" -C "mono/$dir"
done
make -j"${NIX_BUILD_CORES:-3}" -C mono/mini built_sources
make -j"${NIX_BUILD_CORES:-3}" -C mono/mini libmonosgen-2.0.la
mkdir -p "$out/bin"
x86_64-w64-mingw32-strip -o "$out/bin/libmono-2.0-x86_64.dll" mono/mini/.libs/libmonosgen-2.0.dll
cd "$src/.."
