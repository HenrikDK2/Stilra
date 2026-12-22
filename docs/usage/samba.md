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

**Available on**: private networks (ZeroTier or local, [marked private](samba-networks.md)), one network or all. The firewall admits only their
subnets.

## Devices and bans

A first sign-in pins that device; others wait for **Allow** or **Block**.
Five wrong passwords pause the account for 30 minutes; a second pause within
24 hours blocks the person and every device that tried. Ten from one device in
an hour block it for an hour; a second block within 24 hours
is permanent. **Block** bans on every share here; menus allow or
unblock.

## When a shared folder goes

Trashing, deleting or replacing a folder ends its shares and those below it, disconnects everyone and removes people without another share. If that fails, the folder stays. If the folder can't be removed afterwards, the popup says that it is no longer shared. Restoring a folder never shares it again.

Moving or renaming ends sharing too, but people keep their account. Files ends the shares of folders another program deleted when it next starts; until then a new folder there is refused.

## Privacy

Only you read these lists. Trusting a local network must finish on one connection: if it ends or ten minutes pass, trust drops and you trust again.

Sign-ins: `journalctl -t stilra-share-check`.

## When sharing is off

Sharing starts once Samba and the guard run; failures restore the old state. The panel says "Sharing is off: <reason>" with **Retry**, and shows the last refused try, firewall drops included. Waiting devices get **Allow** or **Block**. `samba-wsdd` advertises only where the guard admits.

## Existing shares

Keep shares in Nix, or recreate them in Files once removed. Files can't end shares from Nix or another user; deleting their folder says so.

Without the Samba module, Files deletes your own usershares with their folder. People already connected stay until they disconnect.
