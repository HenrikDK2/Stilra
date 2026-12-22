# Greeter display handoff

Keeps the picture on screen between the login screen and the desktop. With the [NixOS greeter](nix.md#nixos), the display keeper is on by default.
The greeter ends on tty1 on a fresh copy of its last presented frame, not
console SDR, so HDR sign-ins keep the link and picture. Unproven frames, such
as a timed-out sign-in, end on black. The greeter disconnects before it exits,
so its compositor draws no empty frame over the last one for up to 2 s. Over a
copy, the desktop skips its black fade, waiting up to 500 ms for its wallpaper.
Holding the render node open for five seconds delays DRM’s last-close restore.
The desktop takes control independently through logind.

Desktop starts, VT returns and HDR changes keep a link at the planned
mode, changing only differing properties.

## Hidden console on tty1

Restoring tty1 to text mode can trigger a framebuffer console (fbcon)
modeset, so the keeper adds the [`fbcon=vc:2-63`](https://docs.kernel.org/fb/fbcon.html)
kernel parameter. **Boot messages, passphrase prompts and rescue or
emergency shells on tty1 become invisible.** Use tty2 (Ctrl+Alt+F2) for a
text console. If boot stops on a blank screen, boot the previous NixOS
generation.

The keeper stays off by default when boot may prompt for a passphrase: any
`boot.initrd.luks.devices` (including TPM or FIDO2 fallbacks), ZFS with
`boot.zfs.requestEncryptionCredentials` enabled, or bcachefs. Disks unlocked
after early boot (stage-2 `/etc/crypttab`) are not detected: [opt
out](#opt-out) for them and wherever a tty1 console matters.

## Opt out

```nix
services.stilra.greeter.displayKeeper.enable = false;
```

This removes the keeper and kernel parameter; `true` overrides the
passphrase default.

## Check the display

The keeper opens `/dev/dri/renderD128` unless
`services.stilra.greeter.displayKeeper.renderNode` names another node. It
must match the connected card’s device path; otherwise the greeter restores
the console normally.

```sh
grep -H '^connected$' /sys/class/drm/card*-*/status
for node in /sys/class/drm/{card*,renderD*}/device; do
    printf "%s %s\n" "$node" "$(readlink -f "$node")"
done
journalctl -b -k -g 'Console:'
```

The kernel log should report `Console: switching consoles 2-63`.
Compare sign-ins at identical settings. Watch for signal loss, input
banners or black. Inspect
`journalctl -b -g 'display keeper|neutral scanout|greeter frame|display rollback|first display commit'`.
`retained=true`: the neutral frame survived. `content=true`: it held the
greeter's picture. `modeset=false`: the desktop kept the link.

QEMU (virtio-gpu) retained the neutral frame only with the render node hold
and fbcon exclusion; physical signal continuity is unverified.
