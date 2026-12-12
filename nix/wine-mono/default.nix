# Optional standalone build. No package or module imports this derivation.
{
  pkgs ?
    let
      lock = (builtins.fromJSON (builtins.readFile ../../flake.lock)).nodes;
      pin = lock.${lock.root.inputs.nixpkgs}.locked;
    in
    import (builtins.fetchTarball {
      url = "https://github.com/NixOS/nixpkgs/archive/${pin.rev}.tar.gz";
      sha256 = pin.narHash;
    }) { },
}:
let
  version = "11.3.0";
  source = pkgs.fetchurl {
    url = "https://github.com/wine-mono/wine-mono/releases/download/wine-mono-${version}/wine-mono-${version}-src.tar.xz";
    sha256 = "9f4f03285fbeed484980efbb1eba1c19069244aea401d2ff1585e3990782edf7";
  };
  hostLibs = pkgs.lib.makeLibraryPath [
    pkgs.stdenv.cc.cc.lib
    pkgs.zlib
    pkgs.zstd
  ];
in
assert pkgs.stdenv.hostPlatform.system == "x86_64-linux";
pkgs.runCommand "wine-mono-wide-switch-${version}"
  {
    nativeBuildInputs = with pkgs; [
      autoconf
      automake
      libtool
      m4
      patchelf
      perl
      python3
      which
      xz
    ];
  }
  ''
    tar -xJf ${source} --strip-components=1 --exclude='*/mono/external' --wildcards \
      'wine-mono-${version}/mono/*' 'wine-mono-${version}/llvm-mingw-*'
    # The release source archive pins its own Linux-hosted LLVM-MinGW compiler.
    compiler=$PWD/llvm-mingw-20260616-ucrt-ubuntu-22.04-x86_64
    for tool in "$compiler"/bin/*; do
      if [[ ! -L "$tool" ]] && patchelf --print-interpreter "$tool" &>/dev/null; then
        patchelf --set-interpreter "${pkgs.stdenv.cc.bintools.dynamicLinker}" "$tool"
      fi
    done
    export LD_LIBRARY_PATH="${hostLibs}"
    export PATH="$compiler/bin:$PATH"
    patchShebangs --build "$compiler/bin" mono
    unset CC CXX CPP AR AS LD NM RANLIB STRIP OBJCOPY OBJDUMP
    source ${./build.sh} ${./switch.patch}
    install -Dm755 "${./prefix.sh}" "$out/bin/wine-mono-prefix"
    sed -i '1c#!${pkgs.runtimeShell}\nexport PATH=${pkgs.coreutils}/bin' "$out/bin/wine-mono-prefix"
    bash ${./test-prefix.sh} "$out/bin/wine-mono-prefix"
    install -Dm644 mono/LICENSE mono/PATENTS.TXT "$compiler/LICENSE.TXT" -t "$out/share/licenses"
  ''
