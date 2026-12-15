# Share a folder from NixOS

Only the host needs Samba. On a standalone [Stilra system](nix.md), add:

```nix
{
  programs.stilra.sambaAdmin.enable = true;
  networking.networkmanager.enable = true;
  services.samba = { enable = true; nmbd.enable = false; winbindd.enable = false; };
}
```

The module hardens Samba (SMB3, encryption, signing, NTLMv2; no guests,
printers or NetBIOS), enables userdb and adds firewall rules. Samba and
`stilra-share-guard` run only while something is shared.

## Share and invite

In [Files](files.md#network-shares), right-click a folder under your home
folder and choose **Share on network**. Home, hidden and key folders such
as `.ssh` cannot be shared. Each person gets
a share-only account with a generated name and password: no login, shell
or home. Files are read and written as you. Someone you invite before the
folder is shared gets the chosen permission once it is.

Its popover's switch shares the folder. Choose **Add person**, type a name,
press Enter and send the **Address** and one-time password. Person menus
change permissions, devices and passwords.

**Available on** chooses where the folder answers: private networks
(private ZeroTier networks and local networks you marked private), one
network, or all networks. The firewall admits only those links' own
subnets and Samba checks each folder again on every connection.

## Devices and bans

A person's first sign-in pins that device. A sign-in from another device
is refused and you are asked to **Allow** or **Block** it. Five wrong
passwords pause the account for 30 minutes; a second pause within 24 hours
blocks the person and every device that tried. Ten failures from one device
within an hour block it for an hour; a second block within 24 hours is
permanent. Unblock them in sharing settings.
**Block** bans the device on every share here. ZeroTier networks with an
active bridge are refused: a bridge can pose as any member.
Devices show their name or address and last attempt.

## Privacy

Only you read your people, devices, bans and networks. Generated account names stay
visible to local users; display names do not. The guard watches ZeroTier's
saved settings, so a network turning private or public applies at once.

See sign-ins with `journalctl -t stilra-share-check`.

## Existing shares

Keep configured shares in Nix, or remove the declaration, rebuild and
recreate the share in Files.
