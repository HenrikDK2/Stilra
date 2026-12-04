set -eu
raw=$(cd "$(dirname "$0")" && pwd)
cd "$1"
nix shell nixpkgs#{cargo,rustc,gcc,pkg-config,libxkbcommon,wayland,libglvnd,libinput,mesa} -c bash -c 'export PKG_CONFIG_PATH=$(dirname "$(find /nix/store/*-libxkbcommon-*-dev/lib/pkgconfig -name xkbcommon.pc | tail -1)"); bash "$1" "$2"' _ "$raw/build.sh" "$PWD"
