# Share a folder from NixOS

On the host only ([Stilra system](nix.md)), add:

```nix
{
  programs.stilra.sambaAdmin.enable = true;
  networking.networkmanager.enable = true;
  services.samba = { enable = true; nmbd.enable = false; winbindd.enable = false; };
}
```

Samba requires SMB3, signing, encryption and NTLMv2, no guests.
Samba and `stilra-share-guard` run only while sharing.

## Share and invite

In [Files](files.md#network-shares), right-click a home folder: **Share
on network**.
**Add person** creates a share-only account (no login, shell or home), showing
its password once. Files are written as you.

**Available on**: private networks (ZeroTier or local, marked private), one network or all. The firewall admits only their
subnets.

## Trusted networks

Only the connected network can be marked private. Marking records its routers, subnet and LLDP port and pins its HTTPS or SSH key; shares stay closed until that works (a notice if it never answers). Every 30 minutes the router proves the key: **Verified**.
Keyless routers are only **Recognized**. A different key or fingerprint keeps shares closed and asks you to re-trust the network; failures retry promptly. Older marks need two sightings ten minutes apart.

**Verified** means the key holder answered, not that you are home: relays to the real router (WAN or global-IPv6 management, a compromised home device), stolen keys and controlled routers pass. A spoofed ICMP refusal can record "no key"; an older mark may pin an impostor.
Elsewhere use private ZeroTier networks. Passwords always required.

## Devices and bans

A first sign-in pins that device; others wait for **Allow** or **Block**.
Five wrong passwords pause the account for 30 minutes; a second pause within
24 hours blocks the person and every device that tried. Ten from one device in
an hour block it for an hour; a second block within 24 hours
is permanent. **Block** bans on every share here; menus allow or
unblock.

## Privacy

Only you read these lists. Trusting a local network must finish on one connection: if it ends or ten minutes pass, trust drops and you trust again.

Sign-ins: `journalctl -t stilra-share-check`.

## When sharing is off

Sharing starts once Samba and the guard run; failures restore the old state. The panel says "Sharing is off: <reason>" with **Retry**, and shows the last refused try, firewall drops included. Waiting devices get **Allow** or **Block**. `samba-wsdd` advertises only where the guard admits.

## Existing shares

Keep shares in Nix, or recreate them in Files once removed.
