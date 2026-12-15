# Share a folder from NixOS

Enable Samba usershares only on the computer hosting the folder. Connecting
to someone else's share requires no Samba server.

## Configure the host

For a standalone server, replace `alice` with your local login and `ztabc12345`
with the trusted interface shown by `ip -brief address`. For ZeroTier, match
**My virtual IP** in the [panel](panel.md#zerotier). Review existing Samba
settings and firewall rules before merging this example.

```nix
{
  services.samba = {
    enable = true;
    usershares.enable = true;
    openFirewall = false;
    nmbd.enable = false;
    winbindd.enable = false;
    settings.global = {
      interfaces = "lo ztabc12345";
      "bind interfaces only" = true;
      "smb ports" = "445";
      "usershare path" = "/var/lib/samba/usershares";
      "usershare max shares" = 100;
      "usershare owner only" = true;
      "usershare allow guests" = false;
      "map to guest" = "Never";
    };
  };
  users.users.alice.extraGroups = [ "samba" ];
  networking.firewall.interfaces.ztabc12345.allowedTCPPorts = [ 445 ];
}
```

This opens TCP 445 only on the chosen interface. Bring it up before starting
Samba. Rebuild, then log out and back in. Check that `id -nG` lists `samba` and
`systemctl is-active samba-smbd` reports `active`. The group allows publishing
shares. For each person who needs access, register an existing local account
with Samba, for example `sudo smbpasswd -a alice` for Alice. Follow the prompts.

## Share and connect

Right-click a local folder you own in [Files](files.md#network-shares).
Choose **Share on network…**, review the name and select **Share folder**.
Files checks ownership against your current Linux user ID (`id -u`). It leaves
permissions and services unchanged.

Any authenticated Samba user with filesystem access can read the share.
ZeroTier membership alone grants no file access. Copy **SMB address** and
use **Connect to SMB…** on the other computer. If the hostname
doesn't resolve, replace it with the host's virtual IP, keeping the share name.

Under **Manage sharing…**, choose **Stop sharing…** and confirm to block new
connections to your share. Existing sessions may continue. Files cannot stop administrator
shares.
