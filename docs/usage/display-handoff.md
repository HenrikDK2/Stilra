# Greeter display handoff

The NixOS display keeper is off by default. For Stilra sign-ins on tty1,
the greeter displays a fresh black frame. Holding the GPU render node
open for five seconds delays DRM’s last-close restore. The desktop
acquires control independently through logind.

## Check the display

```sh
cat /sys/class/tty/tty0/active
grep -H '^connected$' /sys/class/drm/card*-*/status
for node in /sys/class/drm/{card*,renderD*}/device; do
    printf "%s %s\n" "$node" "$(readlink -f "$node")"
done
grep -H . /sys/class/vtconsole/vtcon*/{name,bind}
journalctl -b -k -g 'Console:|fbcon:'
```

Enable the [NixOS module](nix.md#nixos) option only with a render node
matching the connected card’s device path.

```nix
services.stilra.greeter = {
  enable = true;
  displayKeeper = {
    enable = true;
    renderNode = "/dev/dri/renderD128";
  };
};
```

Rebuild and reboot. Compare sign-ins at identical display settings.
Watch for signal loss or an input banner. Black frames are expected.
Inspect `journalctl -b -g 'display keeper|neutral scanout|display rollback'`.
`inherited display rollback settings` with `retained=true` indicates matching framebuffer
and mode IDs. With `retained=false`, the desktop skips reuse.

## Console limits and recovery

Restoring tty1 to text mode can trigger a framebuffer console (fbcon)
modeset. The sysfs bind flag covers all terminals collectively.

In QEMU (Linux 6.12.117, virtio-gpu), retaining the neutral frame across
text mode required both holding the render node and excluding tty1 from
fbcon. Removing either lost it. A diagnostic commit without a modeset
succeeded even after that loss. These KMS tests simulated login transitions.
Physical signal continuity remains unverified.

Only consider [`fbcon=vc:2-63`](https://docs.kernel.org/fb/fbcon.html)
on machines with a verified dummy console on tty1 and a separate working
recovery console. This boot parameter limits fbcon to tty2 through tty63,
leaving tty1 on its original driver. **It can hide boot or disk unlock
prompts and garble legacy VGA text.** Stilra leaves kernel parameters unchanged.

Test a separate boot entry. Verify the journal reports
`Console: switching consoles 2-63`, test a text login on tty2 and return
to the desktop on tty1. To recover, boot the previous NixOS generation,
remove any experimental console parameter, disable the keeper and rebuild.
