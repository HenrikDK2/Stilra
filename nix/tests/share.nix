{ pkgs, packages, module }:
let
  lan = { address }: { lib, ... }: {
    virtualisation.vlans = [ 1 ];
    networking.interfaces.eth1.ipv4.addresses = lib.mkForce [ { inherit address; prefixLength = 24; } ];
    environment.systemPackages = [ pkgs.samba ];
    # The LAN router proves its SSH host key to the guard.
    services.openssh.enable = true;
  };
  profile = id: address: gateway: {
    connection = { inherit id; type = "ethernet"; interface-name = if id == "lan" then "eth1" else "eth2"; };
    ipv4 = { method = "manual"; address1 = "${address}/24,${gateway}"; };
    ipv6.method = "disabled";
  };
in pkgs.testers.runNixOSTest {
  name = "stilra-share";
  nodes = {
    server = { lib, ... }: {
      imports = [ module ];
      virtualisation.vlans = [ 1 2 ];
      virtualisation.memorySize = 2048;
      networking.useDHCP = false;
      networking.interfaces.eth1.ipv4.addresses = lib.mkForce [ ];
      networking.interfaces.eth2.ipv4.addresses = lib.mkForce [ ];
      networking.networkmanager = {
        enable = true;
        ensureProfiles.profiles = {
          lan = profile "lan" "192.168.1.2" "192.168.1.1";
          public = profile "public" "192.168.2.2" "192.168.2.1";
        };
      };
      networking.nftables.enable = true;
      programs.stilra.enable = true;
      programs.stilra.sambaAdmin.enable = true;
      services.samba = { enable = true; nmbd.enable = false; winbindd.enable = false; };
      users.users.alice = { isNormalUser = true; uid = 1000; password = "test"; };
      users.users.bob = { isNormalUser = true; uid = 1001; password = "test"; };
      environment.systemPackages = [ pkgs.samba pkgs.jq ];
    };
    # The LAN gateway is also the first device; lan2 is a second device.
    lan = lan { address = "192.168.1.1"; };
    lan2 = lan { address = "192.168.1.3"; };
    public = { lib, ... }: {
      virtualisation.vlans = [ 2 ];
      networking.interfaces.eth1.ipv4.addresses = lib.mkForce [ { address = "192.168.2.1"; prefixLength = 24; } ];
      environment.systemPackages = [ pkgs.samba ];
    };
  };

  testScript = ''
    # Stilra file sharing: on-demand services, firewall pairs, trusted network
    # fingerprints and router keys, pinning, bans and Samba hardening. Helper calls run as root
    # with PKEXEC_UID, as pkexec would after authorization.
    import re

    HELPER = "PKEXEC_UID=1000 /etc/stilra/samba-admin"
    FOLDER = "/home/alice/Photos"


    def helper(*args, fail=False):
        quoted = " ".join("'" + a + "'" for a in args)
        status, out = server.execute(f"{HELPER} {quoted} 2>/tmp/helper.err | cat")
        if (status != 0) != fail:
            _, err = server.execute("cat /tmp/helper.err")
            raise Exception(
                f"samba-admin {args[0]} exited {status}, expected "
                f"{'failure' if fail else 'success'}; stderr:\n{err}"
            )
        return out


    def identity(path):
        return server.succeed(f"stat -c '%d %i' {path}").split()


    def change(before, after, path=FOLDER):
        empty = ["", "", "", ""]
        device, inode = identity(path)
        helper("change", path, device, inode, *(before or empty), *(after or empty))


    def smb(node, account, password, command="ls", share="Photos", extra=""):
        return (
            f"smbclient //192.168.1.2/{share} -U '{account}%{password}' "
            f"--option='client min protocol=SMB3' {extra} -c '{command}'"
        )


    def sets():
        return server.succeed("nft list table inet nixos-fw")
[q: 225 lines cut, full log at /tmp/q-rqnqhC.log]
        )

    with subtest("bans survive a reboot"):
        server.shutdown()
        server.start()
        server.wait_for_unit("stilra-share-guard.service")
        server.wait_until_succeeds("nft list set inet nixos-fw stilra-ban4 | grep -q 192.168.1.3")
        lan2.fail(smb(lan2, anna, anna_password) + " --timeout=5")

    with subtest("a user's listener on ZeroTier's port never gets the token"):
        server.succeed(
            "mkdir -p /var/lib/zerotier-one && "
            "echo secrettoken > /var/lib/zerotier-one/authtoken.secret"
        )
        server.succeed(
            "systemd-run --uid=alice --unit=fake-zt -p StandardOutput=file:/tmp/zt-seen "
            "perl -MIO::Socket::INET -e '$s=IO::Socket::INET->new(LocalAddr=>q(127.0.0.1:9993),"
            "Listen=>1,ReuseAddr=>1); "
            "$c=$s->accept; $|=1; print scalar <$c>'"
        )
        server.wait_until_succeeds("ss -ltn | grep -q 127.0.0.1:9993")
        server.succeed("systemctl restart stilra-share-guard.service")
        server.wait_for_unit("stilra-share-guard.service")
        server.succeed("sleep 5; ! grep -q secrettoken /tmp/zt-seen 2>/dev/null")
        server.succeed("systemctl stop fake-zt.service || true")

    with subtest("stopping the firewall stops smbd with the guard instead of exposing it"):
        server.succeed("systemctl stop nftables.service")
        server.wait_until_fails("systemctl is-active samba-smbd.service")
        server.fail("systemctl is-active stilra-share-guard.service")
        lan.fail("timeout 5 bash -c '</dev/tcp/192.168.1.2/445'")
        server.succeed("systemctl start nftables.service stilra-share-guard.service")
        server.wait_for_unit("samba-smbd.service")
        server.wait_until_succeeds("nft list set inet nixos-fw stilra-allow4 | grep -q 192.168.1.0/24")

    with subtest("stopping the last share stops both and empties the sets"):
        change(["Photos", anna, "", "private"], None)
        server.wait_until_fails("systemctl is-active samba-smbd.service")
        server.fail("systemctl is-active stilra-share-guard.service")
        assert "192.168.1.0/24" not in sets()
  '';
}
