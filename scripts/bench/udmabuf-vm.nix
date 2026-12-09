{ flake ? builtins.getFlake (toString /home/user/Stilra), bin, args ? "", env ? "" }:
let
  pkgs = import flake.inputs.nixpkgs { system = "x86_64-linux"; };
  test = builtins.path { path = bin; name = "test-bin"; };
in
pkgs.lib.overrideDerivation (pkgs.vmTools.runInLinuxVM (pkgs.runCommand "udmabuf-vm-run" { memSize = 3072; } ''
  mkdir -p $out
  export HOME=/tmp XDG_RUNTIME_DIR=/tmp
  export VK_DRIVER_FILES=${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.x86_64.json LD_LIBRARY_PATH=${pkgs.vulkan-loader}/lib
  ${env}
  uname -r
  ls -l /dev/udmabuf
  ${test} ${args} 2>&1 | tee $out/log || echo "FAILED $?" | tee -a $out/log
'')) (_: { requiredSystemFeatures = [ ]; })
