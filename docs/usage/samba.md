# Share a folder from NixOS

On the host only (a [Stilra system](nix.md)), add:

```nix
{
  programs.stilra.sambaAdmin.enable = true;
  networking.networkmanager.enable = true;
  services.samba = { enable = true; nmbd.enable = false; winbindd.enable = false; };
}
```

Samba then requires SMB3, signing, encryption and NTLMv2, with no guests,
printers or NetBIOS. Samba and `stilra-share-guard` run only while something
is shared.

## Share and invite

In [Files](files.md#network-shares), right-click a folder under home: **Share
on network** (not home, hidden or key folders).
**Add person** creates a share-only account (no login, shell or home) and
shows its password once. Invitees get access once shared. Files are written
as you.

**Available on**: private networks (private ZeroTier networks and local ones
you marked private), one network or all. The firewall admits only their
subnets; Samba rechecks folders per connection.

## Trusted networks

Marking a network private records its routers' addresses, DHCP
server, subnet and LLDP switch port, and pins the router's HTTPS or SSH
key. Each connection, the router proves that key in a credential-free handshake:
**Verified**. Keyless routers are only **Recognized**. Any
mismatch keeps shares closed and asks you to trust the network again.
Earlier marks are recorded on their next connection.

Stolen router keys or a controlled router still pass; elsewhere use private
ZeroTier networks. Passwords are always required.

## Devices and bans

A first sign-in pins that device; others wait for **Allow** or **Block**.
Five wrong passwords pause the account for 30 minutes; a second pause within
24 hours blocks the person and every device that tried. Ten from one device
within an hour block it for an hour (waiting excepted); a second block within
24 hours is permanent. **Block** bans on every share here; menus allow or
unblock. Bridged ZeroTier networks are
refused.

## Privacy

Only you read your people, devices, bans and networks. Local users see
account names only. Saved ZeroTier settings apply at once; the
guard asks ZeroTier only if root owns its port. Sign-ins:
`journalctl -t stilra-share-check`.

## Existing shares

Keep configured shares in Nix, or remove the declaration, rebuild and
recreate them in Files.
