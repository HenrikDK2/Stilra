# Several monitors on a real kernel: `examples/monitors.rs` of wm-kms drives a virtual card
# while its connectors are plugged and unplugged. Needs no KVM and boots in seconds.
#
#   cargo build -p wm-kms --example monitors
#   nix build --impure --expr 'import ./nix/tests/monitors.nix {
#     pkgs = import (builtins.getFlake (toString ./.)).inputs.nixpkgs { };
#     monitors = .target/debug/examples/monitors; }'
{ pkgs, monitors }:
let
  # Older kernels cannot change the connectors of a virtual card.
  kernel = pkgs.linuxPackages_latest.kernel;
  modules = pkgs.makeModulesClosure {
    kernel = kernel.modules;
    rootModules = [ "vkms" ];
    firmware = pkgs.emptyDirectory;
  };
  program = pkgs.runCommand "monitors" { } ''
    install -Dm755 ${monitors} $out/bin/monitors
  '';
  init = pkgs.writeScript "init" ''
    #!${pkgs.pkgsStatic.busybox}/bin/sh
    export PATH=${pkgs.pkgsStatic.busybox}/bin:${pkgs.kmod}/bin:${program}/bin
    mkdir -p /dev /proc /sys /config /tmp /lib
    mount -t devtmpfs dev /dev
    mount -t proc proc /proc
    mount -t sysfs sys /sys
    ln -s ${modules}/lib/modules /lib/modules
    modprobe vkms create_default_dev=0
    mount -t configfs config /config

    # Connector b reaches only the first CRTC, the others reach all. Two CRTCs, so one
    # monitor of three has to stay dark. Connector c starts unplugged.
    card=/config/vkms/desk
    mkdir $card
    for crtc in 0 1; do
      mkdir $card/crtcs/$crtc $card/planes/primary$crtc $card/planes/cursor$crtc
      echo 1 > $card/planes/primary$crtc/type
      echo 2 > $card/planes/cursor$crtc/type
      ln -s $card/crtcs/$crtc $card/planes/primary$crtc/possible_crtcs/
      ln -s $card/crtcs/$crtc $card/planes/cursor$crtc/possible_crtcs/
    done
    for name in a b c; do
      mkdir $card/encoders/$name $card/connectors/$name
      ln -s $card/encoders/$name $card/connectors/$name/possible_encoders/
      ln -s $card/crtcs/0 $card/encoders/$name/possible_crtcs/
      [ $name = b ] || ln -s $card/crtcs/1 $card/encoders/$name/possible_crtcs/
    done
    plug() { echo 1 > $card/connectors/$1/status; }
    unplug() { echo 2 > $card/connectors/$1/status; }
    unplug c
    echo 1 > $card/enabled

    mkfifo /tmp/look
    : > /tmp/said
    monitors /dev/dri/card0 4 < /tmp/look >> /tmp/said 2>&1 &
    exec 3> /tmp/look
    look() {
      looks=$((looks + 1))
      tries=0
      until [ "$(grep -c looked /tmp/said)" = $looks ] || [ $tries = 50 ]; do
        sleep 0.1
        tries=$((tries + 1))
      done
    }
    step() { look; echo "$1" >> /tmp/said; }
    looks=0
    step "plug c, no CRTC left"; plug c; echo >&3
    step "unplug a, c takes over"; unplug a; echo >&3
    step "unplug all"; unplug b; unplug c; echo >&3
    step "plug a and b"; plug a; plug b; echo >&3
    step "end"
    echo "==== said"; cat /tmp/said; echo "==== done"
    poweroff -f
  '';
  initrd = pkgs.makeInitrd {
    contents = [
      {
        object = init;
        symlink = "/init";
      }
    ];
  };
  expected = pkgs.writeText "expected" ''
    lit Virtual-1 1024x768 pipe 1
    lit Virtual-2 1024x768 pipe 0
    strays 0
    looked
    plug c, no CRTC left
    dark Virtual-3: no available CRTC
    lit Virtual-1 1024x768 pipe 1
    lit Virtual-2 1024x768 pipe 0
    strays 0
    looked
    unplug a, c takes over
    lit Virtual-2 1024x768 pipe 0
    lit Virtual-3 1024x768 pipe 1
    strays 0
    looked
    unplug all
    strays 0
    looked
    plug a and b
    lit Virtual-1 1024x768 pipe 1
    lit Virtual-2 1024x768 pipe 0
    strays 0
    looked
    end
  '';
in
pkgs.runCommand "stilra-monitors" { nativeBuildInputs = [ pkgs.qemu_test ]; } ''
  timeout 300 qemu-system-x86_64 -accel tcg,thread=multi -cpu max -smp 2 -m 1024 \
    -nodefaults -no-reboot -display none -serial stdio \
    -kernel ${kernel}/bzImage -initrd ${initrd}/initrd \
    -append "console=ttyS0 quiet panic=-1" < /dev/null | tr -d '\r' | tee log
  sed '0,/==== said/d; /==== done/,$d' log > said
  diff -u ${expected} said
  cp said $out
''
