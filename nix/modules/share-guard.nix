{ config, lib, pkgs, stilraPackages, ... }:
let
  cfg = config.programs.stilra;
  samba = config.services.samba;
  guard = stilraPackages.stilra-share-guard.override { samba = samba.package; };
  helper = stilraPackages.stilra-samba-admin.override { samba = samba.package; };
  directory = "/var/lib/stilra-samba";
  # The helper creates it with the first share and removes it with the last.
  active = "${directory}/active";
  nftables = config.networking.nftables.enable;
  backend = if nftables then "nftables" else "iptables";
  firewallUnit = if nftables then "nftables.service" else "firewall.service";
  ipset = "${pkgs.ipset}/bin/ipset";
  # Keep in step with packages/stilra-files/share-guard-policy/src/limits.rs.
  limit = "30/minute burst 30 packets";
  # Bans first, then the per-source meter, then only computed pairs.
  # A separate base chain so trusted interfaces and temporary ports cannot
  # bypass it; the accept itself stays in the NixOS input chain.
  nftContent = ''
    set stilra-allow4 { type ifname . ipv4_addr; flags interval; }
    set stilra-allow6 { type ifname . ipv6_addr; flags interval; }
    set stilra-ban4 { type ipv4_addr; flags timeout; }
    set stilra-ban6 { type ipv6_addr; flags timeout; }
    set stilra-banmac { type ether_addr; flags timeout; }
    set stilra-rate4 { type ipv4_addr; flags dynamic, timeout; timeout 2m; size 65535; }
    set stilra-rate6 { type ipv6_addr; flags dynamic, timeout; timeout 2m; size 65535; }

    chain stilra-share {
      type filter hook input priority filter - 1; policy accept;
      tcp dport 445 jump stilra-share-smb
    }

    chain stilra-share-smb {
      ip saddr @stilra-ban4 drop
      ip6 saddr @stilra-ban6 drop
      ether saddr @stilra-banmac drop
      ct state new add @stilra-rate4 { ip saddr limit rate over ${limit} } drop
      ct state new add @stilra-rate6 { ip6 saddr limit rate over ${limit} } drop
      iifname . ip saddr @stilra-allow4 return
      iifname . ip6 saddr @stilra-allow6 return
      # Journal only, so a refused first connection explains itself.
      ct state new limit rate 10/minute burst 5 packets log prefix "stilra-share refused: " level info
      drop
    }
  '';
  iptablesCommands = ''
    ${ipset} create -exist stilra-allow4 hash:net,iface family inet
    ${ipset} create -exist stilra-allow6 hash:net,iface family inet6
    ${ipset} create -exist stilra-ban4 hash:ip family inet timeout 0
    ${ipset} create -exist stilra-ban6 hash:ip family inet6 timeout 0
    ${ipset} create -exist stilra-banmac hash:mac timeout 0
    # Fail closed until the guard refills after this reload.
    ${ipset} flush stilra-allow4
    ${ipset} flush stilra-allow6
    for family in iptables ip6tables; do
      set=stilra-allow4; ban=stilra-ban4; restore=iptables-restore
      if [ "$family" = ip6tables ]; then set=stilra-allow6; ban=stilra-ban6; restore=ip6tables-restore; fi
      # Replace stilra-share and any existing INPUT jumps in one atomic COMMIT
      # transaction so reloads never open a fail-open window on trustedInterfaces
      # or race with concurrent rule edits.
      existing=$($family -w -S INPUT)
      deletes=""
      while IFS= read -r line; do
        if [ "$line" = "-A INPUT -p tcp -m tcp --dport 445 -j stilra-share" ]; then
          deletes="''${deletes}-D INPUT -p tcp --dport 445 -j stilra-share
    "
        fi
      done <<EOF
    $existing
    EOF
      $restore -w --noflush <<EOF
    *filter
    :stilra-share - [0:0]
    -A stilra-share -m set --match-set $ban src -j DROP
    -A stilra-share -m set --match-set stilra-banmac src -j DROP
    -A stilra-share -m conntrack --ctstate NEW -m hashlimit --hashlimit-above 30/min --hashlimit-burst 30 --hashlimit-mode srcip --hashlimit-name stilra-$family -j DROP
    -A stilra-share -m set --match-set $set src,src -j ACCEPT
    -A stilra-share -m conntrack --ctstate NEW -m limit --limit 10/min --limit-burst 5 -j LOG --log-prefix "stilra-share refused: " --log-level 6
    -A stilra-share -j DROP
    ''${deletes}-I INPUT 1 -p tcp --dport 445 -j stilra-share
    COMMIT
    EOF
    done
  '';
  wsdd = config.services.samba-wsdd;
  wsddInterfaces = "/run/stilra-share-guard/wsdd-interfaces";
  wsddStart = pkgs.writeShellScript "stilra-wsdd" ''
    # No interface lists a share: advertise nowhere.
    interfaces=()
    if [ -r ${wsddInterfaces} ]; then
      while IFS= read -r name; do
        [ -n "$name" ] && interfaces+=(--interface "$name")
      done < ${wsddInterfaces}
    fi
    [ "''${#interfaces[@]}" -gt 0 ] || exit 0
    exec ${pkgs.wsdd}/bin/wsdd --shortlog "''${interfaces[@]}" \
      ${lib.optionalString (wsdd.hostname != null) "--hostname ${lib.escapeShellArg wsdd.hostname}"} \
      ${lib.optionalString (wsdd.workgroup != null) "--workgroup ${lib.escapeShellArg wsdd.workgroup}"} \
      ${lib.escapeShellArgs wsdd.extraOptions}
  '';
  wsddFollow = pkgs.writeShellScript "stilra-wsdd-follow" ''
    read_interfaces() {
      if [ -r ${wsddInterfaces} ]; then
        ${pkgs.coreutils}/bin/cat ${wsddInterfaces}
      fi
    }
    prev=$(read_interfaces)
    for _ in 1 2 3 4 5; do
      if [ -n "$prev" ] && ${pkgs.systemd}/bin/systemctl is-active --quiet stilra-share-guard.service; then
        ${pkgs.systemd}/bin/systemctl restart --no-block samba-wsdd.service || exit $?
      else
        ${pkgs.systemd}/bin/systemctl stop --no-block samba-wsdd.service || exit $?
      fi
      curr=$(read_interfaces)
      [ "$curr" = "$prev" ] && exit 0
      prev=$curr
    done
  '';
  # Shared hardening. Samba keeps root to switch to each owner (force user).
  sandbox = {
    NoNewPrivileges = true;
    ProtectSystem = "strict";
    PrivateTmp = true;
    PrivateDevices = true;
    ProtectKernelTunables = true;
    ProtectKernelModules = true;
    ProtectKernelLogs = true;
    ProtectControlGroups = true;
    ProtectClock = true;
    ProtectHostname = true;
    LockPersonality = true;
    MemoryDenyWriteExecute = true;
    RestrictRealtime = true;
    RestrictSUIDSGID = true;
    RestrictNamespaces = true;
    SystemCallArchitectures = "native";
    SystemCallFilter = [ "@system-service" ];
  };
in {
  config = lib.mkIf cfg.sambaAdmin.enable {
    assertions = [{
      assertion = config.networking.firewall.enable && config.networking.networkmanager.enable;
      message = "Stilra file sharing is enforced by the NixOS firewall and follows NetworkManager.";
    }];

    networking.nftables.tables."nixos-fw".content = lib.mkIf nftables (lib.mkAfter nftContent);
    networking.firewall.extraInputRules = lib.mkIf nftables ''
      tcp dport 445 iifname . ip saddr @stilra-allow4 accept
      tcp dport 445 iifname . ip6 saddr @stilra-allow6 accept
    '';
    networking.firewall.extraCommands = lib.mkIf (!nftables) iptablesCommands;
    networking.firewall.extraPackages = lib.mkIf (!nftables) [ pkgs.ipset ];

    # Windows discovery advertises only where a share answers (the guard
    # lists those interfaces) and stops when there are none.
    systemd.services.samba-wsdd = lib.mkIf config.services.samba-wsdd.enable {
      partOf = [ "stilra-share.target" ];
      bindsTo = [ "stilra-share-guard.service" ];
      after = [ "stilra-share-guard.service" ];
      unitConfig = {
        ConditionPathExists = active;
        ConditionFileNotEmpty = wsddInterfaces;
      };
      serviceConfig.ExecStart = lib.mkForce wsddStart;
    };
    systemd.paths.stilra-wsdd-interfaces = lib.mkIf config.services.samba-wsdd.enable {
      wantedBy = [ "multi-user.target" ];
      pathConfig.PathChanged = wsddInterfaces;
    };
    systemd.services.stilra-wsdd-interfaces = lib.mkIf config.services.samba-wsdd.enable {
      description = "Follow the share interfaces in Windows discovery";
      after = [ "stilra-share-guard.service" ];
      serviceConfig = {
        Type = "oneshot";
        ExecStart = wsddFollow;
      };
    };

    systemd.targets.samba.wantedBy = lib.mkForce [ ];
    # Started and stopped by the helper; at boot only when something is shared.
    systemd.targets.stilra-share = {
      description = "Stilra file sharing";
      wants = [ "stilra-share-guard.service" "samba-smbd.service" ]
        ++ lib.optional config.services.samba-wsdd.enable "samba-wsdd.service";
    };

    systemd.services.samba-smbd = {
      wantedBy = lib.mkForce [ "multi-user.target" ];
      partOf = [ "stilra-share.target" ];
      # smbd listens on every interface and relies on the guard's chain, so
      # it never outlives the guard: stopping the guard or the firewall
      # (which stops the guard) stops smbd too.
      bindsTo = [ "stilra-share-guard.service" ];
      after = [ "stilra-share-guard.service" "stilra-share-reconcile.service" ];
      wants = [ "stilra-share-reconcile.service" ];
      unitConfig.ConditionPathExists = active;
      serviceConfig = sandbox // {
        # Samba workers inherit this stream, including its trusted unit attribution.
        StandardOutput = "journal";
        # Let smbd fall back to filesystem space when its quota probe is denied.
        SystemCallFilter = sandbox.SystemCallFilter ++ [ "~quotactl:EPERM" ];
        # Owners' views say whether Samba runs; republish once it does.
        ExecStartPost = "-${helper}/libexec/stilra-samba-admin publish";
        # Shares can be any owner folder under /home; force user keeps each
        # connection to its owner's permissions.
        ProtectHome = false;
        ReadWritePaths = [ "/home" "/var/lib/samba" "-/var/cache/samba" "-/var/log/samba"
          "-/var/lock/samba" "${directory}/pins" "${directory}/owners" ];
        RuntimeDirectory = "samba";
        CapabilityBoundingSet = [ "CAP_SETUID" "CAP_SETGID" "CAP_CHOWN" "CAP_FOWNER"
          "CAP_DAC_OVERRIDE" "CAP_DAC_READ_SEARCH" "CAP_NET_BIND_SERVICE"
          "CAP_SYS_RESOURCE" "CAP_KILL" "CAP_AUDIT_WRITE" ];
        RestrictAddressFamilies = [ "AF_UNIX" "AF_INET" "AF_INET6" "AF_NETLINK" ];
      };
    };

    systemd.services.stilra-share-guard = {
      description = "Stilra file sharing guard";
      wantedBy = [ "multi-user.target" ];
      partOf = [ "stilra-share.target" firewallUnit ];
      # A restarted guard brings smbd and wsdd back, which stopped with it.
      wants = [ "samba-smbd.service" "stilra-share-reconcile.service" ]
        ++ lib.optional config.services.samba-wsdd.enable "samba-wsdd.service";
      after = [ "stilra-share-reconcile.service" firewallUnit "NetworkManager.service" "zerotierone.service" ];
      unitConfig = {
        ConditionPathExists = active;
        ReloadPropagatedFrom = [ firewallUnit ];
      };
      path = [ samba.package ];
      serviceConfig = sandbox // {
        Type = "notify";
        Restart = "on-failure";
        ExecStartPre = [
          "${samba.package}/bin/pdbedit -P \"bad lockout attempt\" -C 5"
          "${samba.package}/bin/pdbedit -P \"lockout duration\" -C 30"
          "${samba.package}/bin/pdbedit -P \"reset count minutes\" -C 30"
        ];
        ExecStart = "${guard}/bin/stilra-share-guard run ${backend}";
        ExecReload = "${pkgs.coreutils}/bin/kill -USR1 $MAINPID";
        # Whatever ended the guard, nothing stays allowed.
        ExecStopPost = "${guard}/bin/stilra-share-guard close ${backend}";
        ProtectHome = true;
        ReadWritePaths = [ directory "/var/lib/samba" "-/var/cache/samba" "-/var/lock/samba" ];
        RuntimeDirectory = "stilra-share-guard";
        RuntimeDirectoryMode = "0755";
        CapabilityBoundingSet = [ "CAP_NET_ADMIN" "CAP_CHOWN" "CAP_FOWNER" "CAP_DAC_OVERRIDE" ];
        RestrictAddressFamilies = [ "AF_UNIX" "AF_INET" "AF_INET6" "AF_NETLINK" ];
      };
    };

    # Runs before the marker condition of Samba and the guard: the marker
    # follows the share list that decodes, never a lost or stale file.
    systemd.services.stilra-share-reconcile = {
      description = "Stilra file sharing marker";
      wantedBy = [ "multi-user.target" ];
      before = [ "stilra-share-guard.service" "samba-smbd.service" "stilra-share.target" ];
      serviceConfig = sandbox // {
        Type = "oneshot";
        RemainAfterExit = true;
        ExecStart = "${helper}/libexec/stilra-samba-admin reconcile";
        ProtectHome = true;
        ReadWritePaths = [ directory ];
        CapabilityBoundingSet = [ "CAP_CHOWN" "CAP_FOWNER" "CAP_DAC_OVERRIDE" ];
        RestrictAddressFamilies = [ "AF_UNIX" ];
      };
    };

    # Runs in the owner's session only when the guard leaves a notice.
    systemd.user.paths.stilra-share-notify = {
      wantedBy = [ "default.target" ];
      pathConfig.DirectoryNotEmpty = "/run/stilra-share-guard/notify/%U";
    };
    systemd.user.services.stilra-share-notify = {
      description = "Stilra file sharing notices";
      serviceConfig.ExecStart = "${guard}/bin/stilra-share-guard notify";
    };
  };
}
