# Greeter display handoff

Keeps the picture from login to desktop. The [NixOS greeter](nix.md#nixos)
enables the display keeper by default. The greeter ends on a fresh copy of its
last presented frame, so HDR sign-ins keep link and picture, even on an
already-HDR connector (session exit restores untagged SDR). Unproven frames
(such as timed-out sign-ins) end on black. The greeter disconnects before exit,
so nothing draws over the last frame for up to 2 s. Over a copy, the desktop
skips its black fade and waits up to 500 ms for wallpaper. Holding the render
node for 5 s delays DRM’s last-close restore.

Desktop starts, VT returns and HDR changes keep a link at the planned mode.

## Hidden console on tty1

Restoring tty1 to text mode can trigger a framebuffer console (fbcon) modeset,
so the keeper adds [`fbcon=vc:2-63`](https://docs.kernel.org/fb/fbcon.html).
**Boot messages, passphrase prompts and rescue shells on tty1 become
invisible.** Use tty2 (Ctrl+Alt+F2). If boot stops blank, boot the previous
NixOS generation.

The keeper stays off by default when boot may prompt for a passphrase:
`boot.initrd.luks.devices` (TPM and FIDO2 too), ZFS
`requestEncryptionCredentials`, or bcachefs. Stage-2 `/etc/crypttab` is not
detected: [opt out](#opt-out) there and wherever tty1 matters.

## Opt out

```nix
services.stilra.greeter.displayKeeper.enable = false;
```

Removes the keeper and kernel parameter; `true` overrides the passphrase
default.

## Check the display

The keeper opens `/dev/dri/renderD128` unless
`services.stilra.greeter.displayKeeper.renderNode` names another node. It must
match the connected card’s device path, or the greeter restores normally.

```sh
grep -H '^connected$' /sys/class/drm/card*-*/status
for node in /sys/class/drm/{card*,renderD*}/device; do
    printf "%s %s\n" "$node" "$(readlink -f "$node")"
done
journalctl -b -k -g 'Console:'
```

The kernel log should report `Console: switching consoles 2-63`. QEMU
(virtio-gpu) kept the frame only with the render node hold and fbcon exclusion;
physical signal continuity is unverified.

## Read the log

Run as root:

```sh
journalctl -b -g 'display keeper|neutral scanout|greeter frame|display rollback|first display commit|login (exit|handoff|first|plain|wallpaper)'
```

`retained=true`: the copy survived. `content=true`: it held the picture.
`modeset=false`: the link stayed.

- Desktop: `login first frame with wallpaper`, `on plain background` or
  `black`; `kept_picture` marks the greeter's picture.
- Warns: `login plain background`, `display rollback inheritance rejected`.
- Wallpaper: `login wallpaper replaced plain background`, `still missing`,
  `arrived during black fade`.
- `map_after_commit_ms`: wallpaper map after first frame; negative before.
- Greeter: `login handoff frame` (`login_screen=false` warns), `login exit
  hold started`/`ended`.

Issue reports keep only desktop messages, no fields.
