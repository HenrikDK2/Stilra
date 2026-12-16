# Share a folder from NixOS

On the host only (a [Stilra system](nix.md)), add:

```nix
{
  programs.stilra.sambaAdmin.enable = true;
  networking.networkmanager.enable = true;
  services.samba = { enable = true; nmbd.enable = false; winbindd.enable = false; };
}
```

Samba then requires SMB3, signing, encryption and NTLMv2, with no guests.
Samba and `stilra-share-guard` run only while sharing.

## Share and invite

In [Files](files.md#network-shares), right-click a folder under home: **Share
on network**.
**Add person** creates a share-only account (no login, shell or home), showing
its password once. Files are written as you.

**Available on**: private networks (ZeroTier or local ones you marked
private), one network or all. The firewall admits only their
subnets.

## Trusted networks

Only the network you are connected to can be marked private. Marking records its routers, subnet and LLDP port and pins
the router's HTTPS or SSH key; shares stay closed until that works (a notice
if the router never answers). Every 30 minutes the router proves that
key: **Verified**.
Keyless routers are only **Recognized**. A different key or fingerprint keeps
shares closed and asks you to trust the network again; failures retry. Older
marks are recorded after two sightings ten minutes apart.

**Verified** means the key holder answered, not that you are home: relays to
the real router (WAN or global-IPv6 management, a compromised home device),
stolen keys and controlled routers pass. A spoofed ICMP refusal
can record "no key"; an older mark may pin an impostor.
Elsewhere use private ZeroTier networks. Passwords are always required.

## Devices and bans

A first sign-in pins that device; others wait for **Allow** or **Block**.
Five wrong passwords pause the account for 30 minutes; a second pause within
24 hours blocks the person and every device that tried. Ten from one device in
an hour block it for an hour; a second block within 24 hours
is permanent. **Block** bans on every share here; menus allow or
unblock.

## Privacy

Only you read your people, devices, bans and networks. Trusting a local network must finish on the same connection: if it ends or ten minutes pass, trust is dropped and you trust again.

Sign-ins: `journalctl -t stilra-share-check`.

## Existing shares

Keep configured shares in Nix, or recreate them in Files after removing them.
