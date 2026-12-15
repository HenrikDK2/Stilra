# Share a folder from NixOS

Only the host needs Samba. On a standalone [Stilra system](nix.md), add:

```nix
{
  programs.stilra.sambaAdmin.enable = true;
  networking.networkmanager.enable = true;
  services.samba = { enable = true; nmbd.enable = false; winbindd.enable = false; };
}
```

The module hardens Samba (SMB3 only, encryption and signing required,
NTLMv2 only, no guests, printers or NetBIOS), enables userdb and adds the
firewall rules for the nftables or iptables backend. Nothing runs until
the first share: `samba-smbd` and `stilra-share-guard` start with it and
stop with the last one. Usershares are disabled.

## Share and invite

In [Files](files.md#network-shares), right-click a folder under your home
folder and choose **Share on network**. Your home folder, hidden folders
and folders holding keys such as `.ssh` cannot be shared. Each person gets
a share-only account with a generated name and password: no login, shell
or home. Files are read and written as you.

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
permanent. Unblock people and devices in the folder's sharing settings.

Check `systemctl status stilra-share-guard` and
`journalctl -t stilra-share-check` for sign-ins.

## Existing shares

Keep configured shares in Nix unless their restrictions match this policy.
To transfer one, remove its declaration, rebuild and recreate it in Files.
