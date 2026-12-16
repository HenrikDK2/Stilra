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

  testScript = builtins.readFile ./share.py;
}
