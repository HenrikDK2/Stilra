# Greeter display handoff

With the [NixOS greeter](nix.md#nixos), the display keeper is on by default.
The greeter ends on a fresh black frame on tty1 instead of restoring console
SDR, so HDR sign-ins keep the display link. Holding the render node open for
five seconds delays DRM’s last-close restore. The desktop acquires control
independently through logind.

Desktop starts, VT returns and HDR changes keep a link at the planned
mode, changing only differing properties.

## Hidden console on tty1

Restoring tty1 to text mode can trigger a framebuffer console (fbcon)
modeset, so the keeper adds the [`fbcon=vc:2-63`](https://docs.kernel.org/fb/fbcon.html)
kernel parameter. **Boot messages, passphrase prompts and rescue or
emergency shells on tty1 become invisible.** Use tty2 (Ctrl+Alt+F2) for a
text console. If boot stops on a blank screen, select the previous NixOS
generation in the boot menu.

The keeper stays off by default when boot may prompt for a passphrase: any
`boot.initrd.luks.devices` (including TPM or FIDO2 fallbacks), ZFS with
`boot.zfs.requestEncryptionCredentials` enabled, or bcachefs. Disks unlocked after early boot (stage-2 `/etc/crypttab`) are
not detected: [opt out](#opt-out) for them and wherever a tty1 console matters. Plymouth does not change this default.

## Opt out

```nix
services.stilra.greeter.displayKeeper.enable = false;
```

This removes both the keeper and the kernel parameter. Setting it to `true`
overrides the passphrase default.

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
Compare sign-ins at identical display settings. Watch for signal loss or an
input banner. Black frames are expected. Inspect
`journalctl -b -g 'display keeper|neutral scanout|display rollback|first display commit'`.
`retained=true`: the neutral frame survived. `modeset=false`: the desktop
kept the link.

Simulated QEMU logins (virtio-gpu) retained the neutral frame only with both
the render node hold and the fbcon exclusion. Physical signal continuity
remains unverified.
