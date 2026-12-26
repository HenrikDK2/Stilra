# The compositor on a real kernel with a virtual card, while monitors come and go and
# another console takes the display. Needs no KVM and no graphics card.
# The last line of its log is "desktop-monitors: PASS (11 steps)".
#
#   cargo build -p stilra-wm -p stilra-fakes
#   nix build --impure --expr 'import ./nix/tests/desktop-monitors.nix {
#     pkgs = import (builtins.getFlake (toString ./.)).inputs.nixpkgs { };
#     programs = .target/debug; }'
{ pkgs, programs }:
let
  # Older kernels cannot change the connectors of a virtual card.
  kernel = pkgs.linuxPackages_latest.kernel;
  modules = pkgs.makeModulesClosure {
    kernel = kernel.modules;
    rootModules = [ "vkms" "virtio_pci" "virtio_input" "9pnet_virtio" "9p" "evdev" ];
    firmware = pkgs.emptyDirectory;
  };
  desktop = pkgs.runCommand "desktop" { } ''
    install -Dm755 -t $out/bin ${programs + "/stilra-wm"} ${programs + "/stilra"} \
      ${programs + "/stilra-fakes"}
    cd $out/bin
    # Without the hash of the store path.
    for program in *; do mv "$program" "''${program#*-}"; done
  '';
  stage2 = pkgs.writeScript "stage2" ''
    #!${pkgs.runtimeShell}
    export PATH=${pkgs.lib.makeBinPath [ desktop pkgs.coreutils pkgs.gnugrep pkgs.dbus pkgs.systemd pkgs.foot ]}
    ln -s ${pkgs.systemd}/lib/udev /etc/udev
    ${pkgs.systemd}/lib/systemd/systemd-udevd --daemon
    udevadm trigger
    udevadm settle

    card=/config/vkms/desk
    mkdir $card
    for n in 0 1; do
      mkdir $card/crtcs/$n $card/encoders/$n $card/connectors/$n
      mkdir $card/planes/primary$n $card/planes/cursor$n
      echo 1 > $card/planes/primary$n/type
      echo 2 > $card/planes/cursor$n/type
      ln -s $card/crtcs/$n $card/planes/primary$n/possible_crtcs/
      ln -s $card/crtcs/$n $card/planes/cursor$n/possible_crtcs/
      ln -s $card/crtcs/$n $card/encoders/$n/possible_crtcs/
      ln -s $card/encoders/$n $card/connectors/$n/possible_encoders/
    done
    echo 1 > $card/enabled

    export HOME=/root XDG_RUNTIME_DIR=/run/user XDG_STATE_HOME=/tmp/state XDG_CONFIG_HOME=/tmp/config
    mkdir -p -m 700 $XDG_RUNTIME_DIR $XDG_STATE_HOME $XDG_CONFIG_HOME
    export DBUS_SYSTEM_BUS_ADDRESS=unix:path=/run/bus WAYLAND_DISPLAY=wayland-9
    export LD_LIBRARY_PATH=${pkgs.lib.makeLibraryPath [ pkgs.vulkan-loader pkgs.zstd ]}
    export FONTCONFIG_FILE=${pkgs.makeFontsConf { fontDirectories = [ pkgs.dejavu_fonts ]; }}
    export VK_DRIVER_FILES=${pkgs.mesa}/share/vulkan/icd.d/lvp_icd.x86_64.json
    dbus-daemon --config-file=${pkgs.dbus}/share/dbus-1/session.conf \
      --address=$DBUS_SYSTEM_BUS_ADDRESS --fork
    stilra-fakes logind > /tmp/logind &
    stilra-wm --backend kms --socket $WAYLAND_DISPLAY --xwayland off --terminal "" --launcher "" \
      > /tmp/wm.log 2>&1 &
    wm=$!

    # Waits until just the expected monitors are lit, on the desktop and in the driver.
    expect() {
      for _ in $(seq 150); do
        shown=$(stilra output 2>/dev/null | cut -d: -f1 | tr '\n' ' ')
        lit=$(grep -c active=1 /sys/kernel/debug/dri/0/state)
        [ "$shown$lit" = "$2" ] && { echo "ok: $1" >&3; return; }
        kill -0 $wm || break
        sleep 0.2
      done
      fail "$1: $shown$lit, not $2"
    }
    plug() { echo 1 > $card/connectors/$1/status; }
    unplug() { echo 2 > $card/connectors/$1/status; }
    console() {
      dbus-send --bus=$DBUS_SYSTEM_BUS_ADDRESS --dest=org.freedesktop.login1 --print-reply \
        /org/freedesktop/login1/seat/seat0 org.freedesktop.login1.Seat.SwitchTo uint32:$1
    }
    fail() { echo "FAILED: $1" >&3; tail -n 60 /tmp/wm.log /tmp/foot >&3; poweroff -f; }
    ticks() { set -- $(cat /proc/$wm/stat); echo $((''${14} + ''${15})); }
    # Nothing changes on the screens, so the session must not work all the time.
    asleep() {
      sleep 8; before=$(ticks); sleep 5; used=$(($(ticks) - before))
      [ $used -le 100 ] || fail "$1: $used of 500 ticks"
      echo "ok: $1 ($used of 500 ticks)" >&3
    }
    # A key of the keyboard goes down (1) or up (0).
    key() {
      time='\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0'
      printf "$time\\1\\0\\$(printf %o $1)\\0\\$2\\0\\0\\0$time\\0\\0\\0\\0\\0\\0\\0\\0" > /dev/input/event0
    }
    # Checksum of what a monitor shows.
    picture() {
      local frame crc rest row
      row=$(timeout 5 head -n 1 /sys/kernel/debug/dri/0/crtc-$1/crc/data) || return 1
      read -r frame crc rest <<< "$row"
      [[ $crc =~ ^[[:xdigit:]]+$ ]] || return 1
      echo "$crc"
    }
    exec 3>&1 > /tmp/steps 2>&1

    expect "boot with two" "Virtual-1 Virtual-2 2"
    sleep 5 # A monitor that leaves right after the start may only be waking up.
    unplug 1; expect "unplug the second" "Virtual-1 1"
    plug 1; expect "plug it in again" "Virtual-1 Virtual-2 2"

    # The overview shows on one monitor. Drawing it for the other one as well would cost the
    # session its renderer. Super+W, which opens it, needs a window.
    foot sleep 600 > /tmp/foot 2>&1 & sleep 5
    first=$(picture 0) && second=$(picture 1) || fail "missing desktop checksum"
    key 125 1; key 17 1; key 17 0
    asleep "overview on one of two"
    left=$(picture 0) && right=$(picture 1) || fail "missing overview checksum"
    key 125 0
    if [ "$first" = "$left" ]; then
      [ "$second" != "$right" ] || fail "no overview"
    else
      [ "$second" = "$right" ] || fail "overview changed both monitors"
    fi
    ! grep "device lost" /tmp/wm.log >&3 || fail "the overview took the renderer"
    kill %%; sleep 2

    unplug 0; expect "unplug the first" "Virtual-2 1"
    plug 0; expect "both again" "Virtual-1 Virtual-2 2"
    console 2; sleep 1; unplug 0; sleep 1; console 1
    expect "unplugged behind another console" "Virtual-2 1"
    console 2; sleep 1; plug 0; sleep 1; console 1
    expect "plugged in behind another console" "Virtual-1 Virtual-2 2"

    # Without a monitor the session waits; it must not look for one all the time.
    unplug 0; unplug 1; expect "both gone" "Virtual-1 0"
    asleep "asleep without a monitor"
    plug 0; plug 1; expect "both back" "Virtual-1 Virtual-2 2"
    echo "all steps passed" >&3
    poweroff -f
  '';
  init = pkgs.writeScript "init" ''
    #!${pkgs.pkgsStatic.busybox}/bin/sh
    export PATH=${pkgs.pkgsStatic.busybox}/bin:${pkgs.kmod}/bin
    mkdir -p /dev /proc /sys /config /tmp /run /lib /etc /root /host
    mount -t devtmpfs dev /dev
    mount -t proc proc /proc
    mount -t sysfs sys /sys
    mkdir -p /dev/pts
    mount -t devpts -o ptmxmode=666 devpts /dev/pts
    mount -t debugfs debug /sys/kernel/debug
    ln -s ${modules}/lib/modules /lib/modules
    for module in virtio_pci virtio_input evdev 9pnet_virtio 9p; do modprobe $module; done
    modprobe vkms create_default_dev=0
    mount -t configfs config /config
    echo root:x:0:0::/root:/bin/sh > /etc/passwd
    echo root:x:0: > /etc/group
    # The programs and the renderer stay on the host: they would make a huge image.
    mount -t 9p -o trans=virtio,version=9p2000.L,ro,msize=262144 store /host
    stage2=$(sed 's/.*stage2=\([^ ]*\).*/\1/' /proc/cmdline)
    mount --bind /host /nix/store
    exec $stage2
  '';
  initrd = pkgs.makeInitrd {
    contents = [
      {
        object = init;
        symlink = "/init";
      }
    ];
  };
in
pkgs.runCommand "stilra-desktop-monitors" { nativeBuildInputs = [ pkgs.qemu_test ]; } ''
  accel="-accel tcg,thread=single -icount shift=0,sleep=off -smp 1"
  if [ -w /dev/kvm ]; then accel="-accel kvm -smp 2"; fi
  timeout 600 qemu-system-x86_64 $accel -cpu max -m 3072 -nodefaults -no-reboot -display none \
    -serial stdio -device virtio-keyboard-pci -device virtio-mouse-pci \
    -virtfs local,path=/nix/store,mount_tag=store,security_model=none,readonly=on,multidevs=remap \
    -kernel ${kernel}/bzImage -initrd ${initrd}/initrd \
    -append "console=ttyS0 quiet panic=-1 stage2=${stage2}" < /dev/null | tr -d '\r' | tee log
  grep -q "all steps passed" log
  grep "^ok: " log > $out
  echo "desktop-monitors: PASS ($(wc -l < $out) steps)"
''
