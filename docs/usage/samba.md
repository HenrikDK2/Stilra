# Share a folder from NixOS

Only the host needs Samba. On a standalone [Stilra system](nix.md), merge
this example with existing settings. Replace `ztabc12345` with the trusted
interface from `ip -brief address`. For ZeroTier, match **My virtual IP** in
the [panel](panel.md#zerotier).

```nix
{
  programs.stilra.sambaAdmin.enable = true;
  services.samba = {
    enable = true;
    openFirewall = false;
    nmbd.enable = false;
    winbindd.enable = false;
    settings.global = {
      interfaces = "lo ztabc12345";
      "bind interfaces only" = true;
      "smb ports" = "445";
      "map to guest" = "Never";
      "usershare max shares" = 0;
    };
  };
  networking.firewall.interfaces.ztabc12345.allowedTCPPorts = [ 445 ];
}
```

Bring up the interface, rebuild and check `systemctl is-active samba-smbd`.
The opt-in module requires Files, Polkit and direct Samba settings without
additional includes or registry shares. It preserves approved definitions
in `/var/lib/stilra-samba/shares.conf` across rebuilds.

## Share and connect

In [Files](files.md#network-shares), click **Share a folder…**, open a folder
you own under your home directory and click **Choose**. Or right-click it
and select **Share on network…**. Review the name and local accounts. Each change needs administrator
approval. Setting your Samba password affects all your SMB connections and
leaves your Linux password unchanged.

Local permissions still apply, including traversal of parent directories.
New files use mode 0600 and directories 0700. Guests and symlink following
are disabled. Copy the SMB address into **Connect to server…** on the other
computer. Substitute the host’s virtual IP if necessary. **Manage sharing…**
lets you change access or stop sharing. Existing sessions may continue.

## Existing shares

Keep configured shares in Nix unless their restrictions match this policy.
To transfer one, record its settings, remove only its original declaration,
rebuild, then recreate it in Files with the same access. Expect an interruption.
Stop the Files share before restoring the original declaration.

For existing usershares, retain your usershare settings instead of setting
the limit to zero. Set `"usershare allow guests" = false;` explicitly and
check membership of the `samba` group after logging in again. Files can stop your own usershares and edit supported
guest-free ones. Their standard read or write settings cover every
authenticated Samba account with filesystem access.
