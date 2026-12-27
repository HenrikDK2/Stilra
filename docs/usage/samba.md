# Share a folder from NixOS

On the host only ([Stilra system](nix.md)), add:

```nix
{
  programs.stilra.sambaAdmin.enable = true;
  networking.networkmanager.enable = true;
  services.samba = { enable = true; nmbd.enable = false; winbindd.enable = false; };
}
```

Connections require SMB3, signing, encryption and NTLMv2; guests are refused.
Samba and `stilra-share-guard` run only while something is shared.

## Share and invite

1. In [Files](files.md#network-shares), right-click a home folder: **Share on network**.
2. Choose **Available on**: private networks (ZeroTier, or local ones [marked private](samba-networks.md)), one network, or all. The firewall admits only their subnets.
3. **Add person** creates a share-only account (no login, shell or home) and shows its password once. Files are written as you.

## Devices and bans

- The first sign-in pins that device. Others wait for **Allow** or **Block**.
- Five wrong passwords pause the account for 30 minutes. A second pause within 24 hours blocks the person and every device that tried.
- Ten wrong passwords from one device in an hour block it for an hour. A second block within 24 hours is permanent.
- **Block** bans on every share here. Menus allow or unblock.

Sign-ins: `journalctl -t stilra-share-check`. Only you can read these lists.
New-device notices use a root-only `0600` socket. Read authentication audits with `journalctl -u samba-smbd.service`. Pending bans survive reloads.

## When a shared folder goes

- **Trash, delete or replace:** ends its shares and those below it, disconnects everyone and removes people without another share. If that fails, the folder stays. If only removing the folder fails, a popup says it is no longer shared. Restoring it never shares it again.
- **Move or rename:** ends sharing; people keep their account.
- **Deleted by another program:** Files ends the shares when it next starts. Until then a new folder there is refused.

## When sharing is off

Sharing starts once Samba and the guard run; failures restore the old state. The panel shows "Sharing is off: <reason>" with **Retry**, and the last refused try, firewall drops included. Waiting devices get **Allow** or **Block** there too. `samba-wsdd` advertises only where the guard admits.

## Existing shares

Keep shares in Nix, or remove them there and recreate them in Files. Files can't end shares from Nix or another user; deleting their folder says so.

Without the Samba module, Files deletes your own usershares with their folder. People already connected stay until they disconnect.
