{ pkgs, packages, module }:
let
  refusedCipher = "AES-256-GCM";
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
    server = {
      imports = [ module ];
      # Named links keep the test driver from assigning IPv4 or IPv6 addresses
      # ahead of NetworkManager's manual profiles.
      virtualisation.interfaces = {
        eth1.vlan = 1;
        eth2.vlan = 2;
      };
      virtualisation.memorySize = 2048;
      networking.useDHCP = false;
      networking.networkmanager = {
        enable = true;
        settings.main.no-auto-default = "*";
        ensureProfiles.profiles = {
          lan = profile "lan" "192.168.1.2" "192.168.1.1";
          public = profile "public" "192.168.2.2" "192.168.2.1";
        };
      };
      networking.nftables.enable = true;
      programs.stilra.enable = true;
      programs.stilra.sambaAdmin.enable = true;
      services.samba = {
        enable = true;
        nmbd.enable = false;
        winbindd.enable = false;
        # Reserve one valid cipher for the client that must be refused.
        settings.global."server smb3 encryption algorithms" = "-${refusedCipher}";
      };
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
    import json
    import re
    from datetime import timedelta
    from shlex import quote

    HELPER = "PKEXEC_UID=1000 /etc/stilra/samba-admin"
    FOLDER = "/home/alice/Photos"
    PDBEDIT = "LC_ALL=C pdbedit -s /etc/samba/smb.conf"
    SAMBA_AUTH_BODY = r"""
        def samba_auth_body:
            strings | sub("^\\s*"; "")
            | startswith("JSON Authentication: ") as $legacy
            | ltrimstr("JSON Authentication: ") | fromjson? | objects
            | select(.type == "Authentication" and ($legacy or (.timestamp | type == "string")))
            | .Authentication | objects
            | select((.clientAccount | type == "string") and (.status | type == "string")
                     and (.remoteAddress | type == "string"));
    """
    SHARE_PEERS = (
        (lan, "eth1", "192.168.1.1", "192.168.1.2"),
        (lan2, "eth1", "192.168.1.3", "192.168.1.2"),
        (public, "eth2", "192.168.2.1", "192.168.2.2"),
    )


    def helper(*args, fail=False):
        quoted = " ".join("'" + a + "'" for a in args)
        status, out = server.execute(f"set -o pipefail; {HELPER} {quoted} 2>/tmp/helper.err | cat")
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


    def smb(node, account, password, command="ls", share="Photos", extra="", min_protocol="SMB3"):
        command_option = "" if command is None else f" -c '{command}'"
        return (
            f"smbclient //192.168.1.2/{share} -U '{account}%{password}' "
            f"--option='client min protocol={min_protocol}' {extra}{command_option}"
        )


    def samba_account_state(account: str) -> dict[str, bool | int | None]:
        flags = r"""
            /^Account Flags:/ {
                rows++
                if (sub(/^Account Flags:[[:blank:]]*\[/, "") &&
                    sub(/\][[:blank:]]*$/, "") && $0 ~ /^[A-Z ]*$/) {
                    valid = 1
                    disabled = index($0, "D") > 0
                    locked = index($0, "L") > 0
                }
            }
            /^Bad password count[[:blank:]]*:/ {
                count_rows++
                sub(/^Bad password count[[:blank:]]*:[[:blank:]]*/, "")
                sub(/[[:blank:]]*$/, "")
                if ($0 ~ /^[0-9]+$/ && length($0) <= 5 && $0 + 0 <= 65535) bad_count = $0
            }
            END {
                if (rows == 1 && valid) printf "present %d %d", disabled, locked
                else printf "present - -"
                printf " %s\n", count_rows == 1 && length(bad_count) ? bad_count : "-"
            }
        """
        query = f"{PDBEDIT} -L -v -u {quote(account)}"
        status, result = server.execute(
            f'if record=$({query} 2>&1); then printf "%s\\n" "$record" | awk {quote(flags)}; '
            'elif printf "%s\\n" "$record" | grep -Fx "Username not found!" >/dev/null; '
            'then echo not-found; else echo query-failed; fi',
        )
        state: dict[str, bool | int | None] = {
            "exists": None, "disabled": None, "locked": None, "bad_password_count": None,
        }
        if status != 0:
            return state

        summary = result.strip()
        if summary == "not-found":
            state["exists"] = False
        elif match := re.fullmatch(r"present ([01-]) ([01-]) (-|[0-9]{1,5})", summary):
            state = {
                "exists": True,
                "disabled": None if match[1] == "-" else match[1] == "1",
                "locked": None if match[2] == "-" else match[2] == "1",
                "bad_password_count": None if match[3] == "-" else int(match[3]),
            }
        return state


    def samba_lockout_policy(name: str) -> int | None:
        prefix = quote(f'account policy "{name}" value is: ')
        extract = quote(
            'index($0, prefix) == 1 { value = substr($0, length(prefix) + 1); '
            'if (value ~ /^[0-9]+$/) print value }'
        )
        status, value = server.execute(
            f"{PDBEDIT} -P {quote(name)} 2>/dev/null | awk -v prefix={prefix} {extract}",
            timeout=timedelta(seconds=5),
        )
        value = value.strip()
        return int(value) if status == 0 and re.fullmatch(r"[0-9]{1,10}", value) else None


    def lockout_observation_time() -> str | None:
        try:
            status, value = server.execute("date +%s.%N", timeout=timedelta(seconds=5))
        except Exception:
            return None
        value = value.strip()
        return value if status == 0 and re.fullmatch(r"[0-9]{1,12}\.[0-9]{9}", value) else None


    def samba_lockout_events(
        account: str, since: str | None, until: str | None
    ) -> dict[str, int] | None:
        if since is None or until is None:
            return None

        counters = {
            "samba_auth_messages": 0,
            "account_audits_outside_unit": 0,
            "account_wrong_password": 0,
            "account_locked_out": 0,
            "account_success": 0,
            "account_other_status": 0,
            "guard_events": 0,
            "account_guard_lockouts": 0,
            "firewall_refusals": 0,
        }
        count_events = SAMBA_AUTH_BODY + r"""
            reduce inputs as $event ($counters;
                (($event.MESSAGE | strings) // "") as $message
                | if $event._SYSTEMD_UNIT == "stilra-share-guard.service" then
                    .guard_events += 1
                    | if $event.SYSLOG_IDENTIFIER == "stilra-share-guard"
                         and $message == ($account + " locked out")
                      then .account_guard_lockouts += 1 else . end
                  elif $event._TRANSPORT == "kernel" then
                    if $message | startswith("stilra-share refused: ")
                    then .firewall_refusals += 1 else . end
                  elif $event._SYSTEMD_UNIT == "samba-smbd.service" or $event._COMM == "smbd" then
                    (($message | samba_auth_body) // null) as $auth
                    | if $auth == null then . else
                        .samba_auth_messages += 1
                        | if (($auth.clientAccount | strings | ascii_downcase) // "") != $account then .
                          elif $event._SYSTEMD_UNIT != "samba-smbd.service" then .account_audits_outside_unit += 1
                          elif $auth.status == "NT_STATUS_WRONG_PASSWORD" then .account_wrong_password += 1
                          elif $auth.status == "NT_STATUS_ACCOUNT_LOCKED_OUT" then .account_locked_out += 1
                          elif $auth.status == "NT_STATUS_OK" then .account_success += 1
                          else .account_other_status += 1 end
                      end
                  else . end)
        """
        status, result = server.execute(
            f"journalctl -b --since=@{quote(since)} --until=@{quote(until)} --no-pager -o json "
            "--output-fields=MESSAGE,_SYSTEMD_UNIT,_COMM,SYSLOG_IDENTIFIER,_TRANSPORT "
            "_SYSTEMD_UNIT=samba-smbd.service + _COMM=smbd + "
            "_SYSTEMD_UNIT=stilra-share-guard.service + _TRANSPORT=kernel 2>/dev/null | "
            f"jq -cn --arg account {quote(account.lower())} --argjson counters {quote(json.dumps(counters))} "
            f"{quote(count_events)} 2>/dev/null",
            timeout=timedelta(seconds=5),
        )
        if status != 0:
            return None

        observed = json.loads(result)
        if (isinstance(observed, dict) and observed.keys() == counters.keys()
            and all(type(count) is int and count >= 0 for count in observed.values())):
            return observed
        return None


    def wait_for_samba_lockout(account: str, observed_since: str | None) -> None:
        last: dict[str, bool | int | None] = {
            "exists": None, "disabled": None, "locked": None, "bad_password_count": None,
        }
        peak_bad_count: int | None = None

        def locked(_last_try: bool) -> bool:
            nonlocal last, peak_bad_count
            last = samba_account_state(account)
            count = last["bad_password_count"]
            if type(count) is int:
                peak_bad_count = count if peak_bad_count is None else max(peak_bad_count, count)
            return last["locked"] is True

        # Use the driver's existing observation window with an unlogged query.
        try:
            with server.nested("waiting for Samba account lockout"):
                retry(locked)
        except Exception:
            observed_until = lockout_observation_time()
            state = last | {"peak_bad_password_count": peak_bad_count}
            print(f"Samba lockout account state {json.dumps(state)}")
            try:
                events = samba_lockout_events(account, observed_since, observed_until)
                print(f"Share lockout event counts {json.dumps(events)}")
            except Exception as error:
                print(f"Could not count lockout events ({type(error).__name__})")
            try:
                health = {}
                for unit in ("samba-smbd.service", "stilra-share-guard.service"):
                    status, _ = server.execute(
                        f"systemctl is-active --quiet {unit}", timeout=timedelta(seconds=5)
                    )
                    health[unit] = True if status == 0 else False if status in (3, 4) else None
                print(f"Share service health {json.dumps(health)}")
                policy = {
                    name: samba_lockout_policy(name)
                    for name in ("bad lockout attempt", "lockout duration", "reset count minutes")
                }
                print(f"Samba lockout policy {json.dumps(policy)}")
            except Exception as error:
                print(f"Could not collect lockout diagnostics ({type(error).__name__})")
            raise


    def source_ban_summary(command: str) -> dict[str, int | None] | None:
        try:
            status, summary = server.execute(command, timeout=timedelta(seconds=5))
            if status == 0:
                observed = json.loads(summary)
                if isinstance(observed, dict) and all(
                    count is None or type(count) is int for count in observed.values()
                ):
                    return observed
        except Exception:
            pass
        return None


    def source_ban_state(peer: str) -> dict[str, int | None] | None:
        count_state = r"""
            ($neighbours | map(.lladdr | strings | ascii_downcase)) as $macs
            | def matches:
                .key as $key | $key == ("ip:" + $peer) or any($macs[]; ("mac:" + .) == $key);
            [.strikes[] | select(.reason == "source")] as $strikes
            | [$strikes[] | select(matches)] as $matching_strikes
            | [.banned[] | select(.reason == "source")] as $bans
            | {
                source_strikes: ($strikes | length),
                peer_ip_strikes: ([$matching_strikes[] | select(.key | startswith("ip:"))] | length),
                peer_mac_strikes: ([$matching_strikes[] | select(.key | startswith("mac:"))] | length),
                oldest_peer_strike_age_seconds: ([$matching_strikes[] | $now - .at] | max),
                source_bans: ($bans | length),
                peer_bans: ([$bans[] | select(matches)] | length),
                neighbour_mac_count: ($macs | length)
              }
        """
        return source_ban_summary(
            f'neighbours=$(ip -j neighbour show to {quote(peer)} 2>/dev/null) && now=$(date +%s) && '
            f'jq -ec --arg peer {quote(peer)} --argjson neighbours "$neighbours" --argjson now "$now" '
            f'{quote(count_state)} /var/lib/stilra-samba/bans.json 2>/dev/null'
        )


    def source_ban_events(
        peer: str, since: str | None, until: str | None
    ) -> dict[str, int | None] | None:
        if since is None or until is None:
            return None

        count_events = SAMBA_AUTH_BODY + r"""
            def peer_auth:
                samba_auth_body | select(.remoteAddress | startswith("ipv4:" + $peer + ":")
                    or startswith("ipv6:::ffff:" + $peer + ":"));
            reduce inputs as $event (
                {peer_auth_records: 0, peer_trusted_failures: 0, peer_audits_outside_unit: 0,
                 guard_records: 0, guard_persistence_errors: 0, peer_firewall_refusals: 0};
                if $event._SYSTEMD_UNIT == "stilra-share-guard.service" then
                    .guard_records += 1
                    | if $event.MESSAGE == "could not persist ban state"
                      then .guard_persistence_errors += 1 else . end
                elif $event._TRANSPORT == "kernel" then
                    if ($event.MESSAGE | strings | startswith("stilra-share refused: ")
                        and contains(" SRC=" + $peer + " ")) // false
                    then .peer_firewall_refusals += 1 else . end
                else
                    (($event.MESSAGE | peer_auth) // null) as $auth
                    | if $auth == null then . else
                        .peer_auth_records += 1
                        | if $event._SYSTEMD_UNIT != "samba-smbd.service" then .peer_audits_outside_unit += 1
                          elif $auth.status != "NT_STATUS_OK" then .peer_trusted_failures += 1
                          else . end
                      end
                end)
        """
        return source_ban_summary(
            f"set -o pipefail; journalctl -b --since=@{quote(since)} --until=@{quote(until)} "
            "--no-pager -o json --output-fields=MESSAGE,_SYSTEMD_UNIT,_TRANSPORT 2>/dev/null | "
            f"jq -cn --arg peer {quote(peer)} {quote(count_events)} 2>/dev/null"
        )


    def wait_for_held_smb(name, phase):
        path = f"/tmp/{name}"
        try:
            lan.wait_until_succeeds(
                f"test -f {path}-{phase} || test -f {path}-done", timeout=timedelta(seconds=30),
            )
            lan.succeed(f"test -f {path}-{phase}")
        except Exception:
            print(f"Held SMB fixture {name} did not reach {phase}")
            try:
                _, summary = lan.execute(
                    "for marker in open released done; do "
                    f"if test -f {path}-$marker; then echo $marker; fi; done; "
                    f"if test -f {path}-status; then printf 'client exit status '; cat {path}-status; fi; "
                    f"if test -f {path}.log; then stat -c 'client log bytes %s' {path}.log; fi",
                    timeout=timedelta(seconds=5),
                )
                print(summary)
            except Exception as error:
                print(f"Could not collect held SMB diagnostics ({type(error).__name__})")
            raise


    def hold_smb(name, account, password, first_entry, after, share="Photos"):
        path = f"/tmp/{name}"
        lan.succeed(f"mkfifo -m 0600 {path}-resume")
        # smbclient processes local ! commands on stdin, so pause inside the open connection.
        commands = f"ls\n!touch {path}-open && cat {path}-resume >/dev/null && touch {path}-released\n{after}\n"
        client = smb(lan, account, password, command=None, share=share)
        status, _ = lan.execute(
            f"umask 077; (result=0; timeout 120 stdbuf -oL {client} <<< {quote(commands)} || result=$?; "
            f"printf '%s\\n' \"$result\" >{path}-status; touch {path}-done) </dev/null >{path}.log 2>&1 &",
            timeout=timedelta(seconds=5),
        )
        assert status == 0, f"Could not start held SMB fixture {name} (exit {status})"
        wait_for_held_smb(name, "open")
        lan.succeed(f"grep -Fwq -- {quote(first_entry)} {path}.log")


    def release_held_smb(*names):
        for name in names:
            lan.succeed(f"timeout 5 sh -c 'echo go >/tmp/{name}-resume'", timeout=timedelta(seconds=10))
        for name in names:
            wait_for_held_smb(name, "done")
            lan.succeed(f"test -f /tmp/{name}-released")


    def sets():
        return server.succeed("nft list table inet nixos-fw")


    def guard_pid():
        return server.succeed("systemctl show -p MainPID --value stilra-share-guard").strip()


    def wait_for_share_networks():
        try:
            server.wait_for_unit("NetworkManager.service")
            for profile, device in (("lan", "eth1"), ("public", "eth2")):
                # The profile installer is a oneshot that goes inactive when it finishes.
                server.wait_until_succeeds(f"nmcli connection show id {profile}")
                server.wait_until_succeeds(f"nmcli connection up id {profile} ifname {device}")

            for peer, device, peer_ip, server_ip in SHARE_PEERS:
                peer.wait_until_succeeds(f"ping -c1 -I eth1 {server_ip}")
                server.wait_until_succeeds(f"ping -c1 -I {device} {peer_ip}")
        except Exception:
            _, status = server.execute(
                "nmcli device status; nmcli connection show; ip -br address; ip -4 route; "
                "journalctl -b -n 80 -u NetworkManager -u NetworkManager-ensure-profiles --no-pager"
            )
            print(f"Share server networking:\n{status}")
            for peer, _, peer_ip, _ in SHARE_PEERS:
                _, routes = peer.execute("ip -br address; ip -4 route")
                print(f"Share peer {peer_ip} networking:\n{routes}")
            raise


    def wait_for_owner_view(view, query, requirement):
        try:
            server.wait_until_succeeds(
                f"runuser -u alice -- jq -e {quote(query)} {view} >/dev/null",
                timeout=timedelta(seconds=30),
            )
        except Exception:
            print(f"Owner view did not publish {requirement}")
            network_rows = (
                '[.[] | {lan_address: (.addresses | index("192.168.1.2") != null), '
                'lan_profile: (.name == "lan"), share_count: (.shares | length), '
                'photos: (.shares | index("Photos") != null)}]'
            )
            owner_summary = (
                '{pin_count: (.pins | length), device_count: (.devices | length)}, '
                f'((.networks // []) | {network_rows})'
            )
            try:
                _, status = server.execute(
                    "systemctl is-active stilra-share-guard.service; "
                    f"echo 'Owner view'; runuser -u alice -- jq -c {quote(owner_summary)} {view}; "
                    f"echo 'Guard view'; jq -c {quote(network_rows)} /run/stilra-share-guard/networks.json",
                    timeout=timedelta(seconds=5),
                )
                print(status)
            except Exception as error:
                print(f"Could not collect owner view diagnostics ({error})")
            raise


    start_all()
    server.wait_for_unit("multi-user.target")
    lan.wait_for_unit("multi-user.target")
    lan.wait_for_unit("sshd.service")
    wait_for_share_networks()

    with subtest("nothing shared: nothing runs and nothing is allowed"):
        server.fail("systemctl is-active samba-smbd.service")
        server.fail("systemctl is-active stilra-share-guard.service")
        assert "192.168.1.0/24" not in sets()
        lan.fail("timeout 5 bash -c '</dev/tcp/192.168.1.2/445'")

    server.succeed(f"install -d -o alice -m 0700 {FOLDER} /home/alice/.ssh")
    server.succeed(f"echo hello > {FOLDER}/hello.txt && chown alice {FOLDER}/hello.txt")
    server.succeed("chmod 0711 /home/alice")

    with subtest("sharing the home folder or a key folder is refused"):
        helper(
            "change",
            "/home/alice",
            *identity("/home/alice"),
            "",
            "",
            "",
            "",
            "Home",
            "",
            "",
            "private",
            fail=True,
        )
        helper(
            "change",
            "/home/alice/.ssh",
            *identity("/home/alice/.ssh"),
            "",
            "",
            "",
            "",
            "Keys",
            "",
            "",
            "private",
            fail=True,
        )

    with subtest("the first share starts Samba and the guard"):
        change(None, ["Photos", "", "", "private"])
        server.wait_for_unit("stilra-share-guard.service")
        server.wait_for_unit("samba-smbd.service")
        server.succeed("test -S /run/stilra-share-guard/check/notices")
        server.succeed("test \"$(stat -c '%u:%a' /run/stilra-share-guard/check)\" = 0:700")
        server.fail("runuser -u bob -- test -x /run/stilra-share-guard/check")

    anna, anna_password = helper("add", "Anna", FOLDER).split()

    with subtest("a person invited before sharing cannot sign in"):
        server.succeed(f"pdbedit -L -v -u {anna} | grep 'Account Flags' | grep -q D")
        server.succeed(
            f"runuser -u alice -- jq -e '.people[0].pending == \"{FOLDER}\"' "
            "/var/lib/stilra-samba/owners/1000.json"
        )

    uuid = server.succeed("nmcli -g connection.uuid connection show lan").strip()
    mac = server.succeed("ip -j neigh show 192.168.1.1 | jq -r '.[0].lladdr'").strip()
    change(["Photos", "", "", "private"], ["Photos", anna, "", "private"])
    server.succeed(f"pdbedit -L -v -u {anna} | grep 'Account Flags' | grep -vq D")
    server.succeed(
        "runuser -u alice -- jq -e '.people[0].pending == null' /var/lib/stilra-samba/owners/1000.json"
    )

    with subtest("a LAN not marked private is closed"):
        lan.fail(smb(lan, anna, anna_password) + " --timeout=5")

    with subtest("marking it private opens it and the first device pins"):
        helper("trust", f"ethernet:{uuid}:{mac}", "Home")
        server.wait_until_succeeds("nft list set inet nixos-fw stilra-allow4 | grep -q 192.168.1.0/24")
        lan.succeed(smb(lan, anna, anna_password, "get hello.txt /tmp/hello.txt"))
        server.succeed(f"grep -q {anna} /var/lib/stilra-samba/pins/pins.json")

    NETWORKS = "/var/lib/stilra-samba/networks/1000.json"
    ALLOWED_STATE = "/run/stilra-share-guard/allowed.json"
    ALLOWED = "nft list set inet nixos-fw stilra-allow4 | grep -q 192.168.1.0/24"

    with subtest("trusting records the fingerprint and pins the router's key"):
        server.wait_until_succeeds(f"jq -e '.private[0].anchor | startswith(\"ssh:\")' {NETWORKS}")
        server.succeed(
            f"jq -e '.private[0].fingerprint.routers[0] == \"192.168.1.1 {mac}\"' {NETWORKS}"
        )
        server.succeed(f"jq -e '.private[0].fingerprint.prefixes == [\"192.168.1.0/24\"]' {NETWORKS}")

    with subtest("a router with another key keeps shares closed until trusted again"):
        lan.succeed("rm /etc/ssh/ssh_host_* && ssh-keygen -A && systemctl restart sshd")
        server.succeed("nmcli connection down lan && nmcli connection up lan")
        lan.wait_until_succeeds("ping -c1 -I eth1 192.168.1.2")
        server.wait_until_succeeds(f"! {ALLOWED}")
        server.wait_until_succeeds(
            "grep -l 'looks different' /run/stilra-share-guard/notify/1000/*.json"
        )
        lan.fail(smb(lan, anna, anna_password) + " --timeout=5")
        server.succeed("rm -f /run/stilra-share-guard/notify/1000/*.json")
        helper("trust", f"ethernet:{uuid}:{mac}", "Home")
        server.wait_until_succeeds(ALLOWED)
        server.wait_until_succeeds(f"jq -e '.private[0].anchor | startswith(\"ssh:\")' {NETWORKS}")
        listing = lan.succeed(smb(lan, anna, anna_password))
        assert re.search(r"\bhello\.txt\b", listing), listing
        disk = re.search(r"(\d+) blocks of size (\d+)\. (\d+) blocks available", listing)
        assert disk, listing
        blocks, block_size, available = map(int, disk.groups())
        assert blocks > 0 and block_size > 0 and available <= blocks, listing

    with subtest("Samba receives EPERM for quota probes and retains its syscall allowlist"):
        unit = server.succeed("systemctl cat samba-smbd.service")
        assert "SystemCallFilter=~quotactl:EPERM" in unit.splitlines(), unit
        assert not re.search(r"^SystemCallErrorNumber=", unit, re.M), unit
        show_filter = "systemctl show -p SystemCallFilter --value"
        samba_filter = server.succeed(f"{show_filter} samba-smbd.service").split()
        guard_filter = server.succeed(f"{show_filter} stilra-share-guard.service").split()
        assert samba_filter and not samba_filter[0].startswith("~"), samba_filter
        assert samba_filter == guard_filter, (samba_filter, guard_filter)
        assert {"quotactl", "quotactl_fd"}.isdisjoint(samba_filter), samba_filter

    with subtest("each owner reads only their own people and devices"):
        view = "/var/lib/stilra-samba/owners/1000.json"
        wait_for_owner_view(view, f'.pins["{anna}"][0]', "the pinned device")
        server.succeed(f"runuser -u alice -- jq -e '.people[0].name == \"Anna\"' {view}")
        for path in [
            view,
            "/var/lib/stilra-samba/people.json",
            "/var/lib/stilra-samba/pins/pins.json",
            "/var/lib/stilra-samba/networks/1000.json",
        ]:
            server.fail(f"runuser -u bob -- cat {path}")
        server.fail("getent passwd | grep -q Anna")
        wait_for_owner_view(
            view,
            '.networks[] | select(.addresses | index("192.168.1.2"))'
            ' | select(.name == "lan") | .shares | index("Photos")',
            "the Photos share on the LAN profile",
        )
        server.succeed(f"runuser -u alice -- jq -e '.devices[\"mac:{mac}\"].seen > 0' {view}")

    with subtest(
        "hardening: guests, anonymous, old protocols, NTLMv1 and unencrypted sessions are refused"
    ):
        lan.fail("smbclient -N -L //192.168.1.2")
        lan.fail(smb(lan, "guest", ""))
        for old in ["NT1", "SMB2_10"]:
            lan.fail(
                smb(
                    lan,
                    anna,
                    anna_password,
                    extra=f"--option='client max protocol={old}' --option='client min protocol=NT1'",
                )
            )
        lan.fail(smb(lan, anna, anna_password, extra="--option='client ntlmv2 auth=no'"))

        encryption = server.succeed(
            "testparm -s --parameter-name='server smb encrypt' /etc/samba/smb.conf 2>/dev/null"
        )
        assert encryption.strip() == "required", "Samba must require encryption"
        status, _ = lan.execute(smb(
            lan, anna, anna_password, min_protocol="SMB3_11", extra="-m SMB3_11 --client-protection=encrypt",
        ), timeout=timedelta(seconds=30))
        assert status == 0, f"Encrypted SMB3.1.1 control failed with status {status}"

        cursor = server.succeed("journalctl -b -n1 --show-cursor -o cat | sed -n 's/^-- cursor: //p'").strip()
        assert cursor, "Missing journal cursor before encryption refusal"
        # The client can sign and negotiate SMB3.1.1, but offers no cipher the server accepts.
        status, _ = lan.execute(smb(
            lan, anna, anna_password, min_protocol="SMB3_11",
            extra="-m SMB3_11 --client-protection=sign --option='client smb3 encryption algorithms=${refusedCipher}'",
        ), timeout=timedelta(seconds=30))
        assert status != 0, "Samba accepted a client with no shared encryption cipher"
        # With --grep, -n1 searches backward from the cursor.
        server.wait_until_succeeds(
            f"journalctl -b -u samba-smbd.service --after-cursor={quote(cursor)} -o cat --no-pager "
            r"--grep='reject session .*dialect\[0x0311\] as encryption is required' | grep -q 'encryption is required'",
            timeout=timedelta(seconds=15),
        )

    with subtest("a symlink out of the share is refused"):
        server.succeed(f"ln -s /etc {FOLDER}/escape && chown -h alice {FOLDER}/escape")
        lan.fail(smb(lan, anna, anna_password, "get escape/passwd /tmp/passwd"))

    with subtest("forged connection-check records from a local user are ignored"):
        record = (
            "SYSLOG_IDENTIFIER=stilra-share-check\\nSTILRA_EVENT=refused\\nSTILRA_ACCOUNT=x\\n"
            "STILRA_IP=192.168.1.3\\nSTILRA_SHARE=photos\\nSTILRA_DEVICE=ip:192.168.1.3\\nMESSAGE=x\\n"
        )
        for _ in range(25):
            server.succeed(f"printf '{record}' | runuser -u bob -- logger --journald")
        server.sleep(3)
        server.fail("nft list set inet nixos-fw stilra-ban4 | grep -q 192.168.1.3")

    with subtest("a second device is refused, noticed, allowed, then blocked"):
        lan2.fail(smb(lan2, anna, anna_password), timeout=timedelta(seconds=30))
        wait_for_owner_view(view, '[.waiting[][]] | length == 1', "the second device")
        notice_matches = (
            'any(.[]; . as $notice | ($owner[0].waiting[$notice.account // ""] // [])'
            ' | index($notice.device) != null)'
        )
        notice_dir = "/run/stilra-share-guard/notify/1000"
        try:
            server.wait_until_succeeds(
                f"jq -es --slurpfile owner {view} {quote(notice_matches)} {notice_dir}/*.json >/dev/null 2>&1",
                timeout=timedelta(seconds=30),
            )
        except Exception:
            try:
                _, status = server.execute(
                    "systemctl is-active stilra-share-guard.service samba-smbd.service; "
                    f"find {notice_dir} -maxdepth 1 -name '*.json' -printf '.' 2>/dev/null | wc -c",
                    timeout=timedelta(seconds=5),
                )
                print(f"Guard and Samba state, then queued notice count:\n{status}")
            except Exception as error:
                print(f"Could not collect device notice diagnostics ({type(error).__name__})")
            raise
        waiting = server.succeed(
            f"runuser -u alice -- jq -r '.waiting[][0]' {view}"
        ).strip()
        helper("pin", anna, waiting)
        lan2.succeed(smb(lan2, anna, anna_password))
        helper("restrict", "ban", waiting)
        server.wait_until_succeeds("nft list set inet nixos-fw stilra-banmac | grep -q :")
        lan2.fail(smb(lan2, anna, anna_password) + " --timeout=5")

    with subtest("a firewall reload refills allows and keeps bans"):
        server.succeed("systemctl reload nftables.service")
        server.wait_until_succeeds("nft list set inet nixos-fw stilra-allow4 | grep -q 192.168.1.0/24")
        lan.succeed(smb(lan, anna, anna_password))
        lan2.fail(smb(lan2, anna, anna_password) + " --timeout=5")
        helper("unban", waiting)
        server.wait_until_succeeds("! nft list set inet nixos-fw stilra-banmac | grep -q :")
        lan2.succeed(smb(lan2, anna, anna_password))

    with subtest("the public network never reaches a private share"):
        public.succeed("ping -c1 -I eth1 192.168.2.2")
        public.fail("timeout 5 bash -c '</dev/tcp/192.168.2.2/445'")

    with subtest("withdrawing a folder cuts its open session while another share stays up"):
        TRIPS = "/home/alice/Trips"
        server.succeed(f"install -d -o alice -m 0700 {TRIPS}")
        server.succeed(f"echo sun > {TRIPS}/sun.txt && chown alice {TRIPS}/sun.txt")
        carl, carl_password = helper("add", "Carl", TRIPS).split()
        change(None, ["Trips", carl, "", "private"], TRIPS)
        lan.wait_until_succeeds(smb(lan, carl, carl_password, share="Trips"), timeout=timedelta(seconds=30))
        # Both list their folder, wait, and list it again on the same connection.
        hold_smb("anna", anna, anna_password, "hello.txt", "ls")
        hold_smb("carl", carl, carl_password, "sun.txt", "ls", share="Trips")
        helper("restrict", "withdraw", TRIPS)
        release_held_smb("anna", "carl")
        lan.succeed("test $(grep -c hello.txt /tmp/anna.log) = 2")
        lan.succeed("test $(grep -c sun.txt /tmp/carl.log) = 1")
        server.succeed("systemctl is-active samba-smbd.service")
        server.fail(f"pdbedit -L -u {carl}")
        server.fail(f"getent passwd {carl}")
        server.fail(f"grep -rq {carl} /var/lib/stilra-samba /etc/userdb")
        # A new folder of that name belongs to nobody.
        server.succeed(f"rm -r {TRIPS} && install -d -o alice -m 0700 {TRIPS}")
        lan.fail(smb(lan, carl, carl_password, share="Trips"))
        lan.fail(smb(lan, anna, anna_password, share="Trips"))

    with subtest("a folder that takes a shared one's place is refused and its share is pruned"):
        WORK = "/home/alice/Work"
        server.succeed(f"install -d -o alice -m 0700 {WORK}")
        change(None, ["Work", anna, "", "private"], WORK)
        lan.wait_until_succeeds(smb(lan, anna, anna_password, share="Work"))
        server.succeed(f"mv {WORK} {WORK}2 && install -d -o alice -m 0700 {WORK}")
        lan.fail(smb(lan, anna, anna_password, share="Work"))
        helper("restrict", "prune")
        server.fail("grep -q Work /var/lib/stilra-samba/shares.conf")
        lan.succeed(smb(lan, anna, anna_password))

    with subtest("someone who may no longer edit loses that at once"):
        change(["Photos", anna, "", "private"], ["Photos", "", anna, "private"])
        lan.succeed(smb(lan, anna, anna_password, "mkdir first"))
        hold_smb("edit", anna, anna_password, "first", "mkdir second")
        change(["Photos", "", anna, "private"], ["Photos", anna, "", "private"])
        release_held_smb("edit")
        server.succeed(f"test -d {FOLDER}/first -a ! -e {FOLDER}/second")

    with subtest("idle guard: no wakeups, small memory"):
        pid = guard_pid()
        assert pid.isdecimal() and int(pid) > 0, "Share guard has no live PID"
        since = server.succeed("date +%s").strip()
        sessions = "smbstatus --processes --json 2>/dev/null"
        neighbours = "ip -j neighbour show"
        photos = f"jq -e '.shares.photos | length > 0' {ALLOWED_STATE} >/dev/null"
        pinned = []
        sample_window = f"--since=@{quote(since)}"
        wake_sources = (
            f"awk '/^(eventfd-count|clockid|ticks|it_value):/ {{print FILENAME, $0}}' /proc/{pid}/fdinfo/*"
        )
        sources_before = ""

        def guard_sample():
            data = server.succeed(f"date +%s.%N; cat /proc/{pid}/stat /proc/{pid}/status")
            observed, stat, status = data.split("\n", 2)
            start = stat.rsplit(")", 1)[1].split()[19]
            switches = re.findall(r"ctxt_switches:\s+(\d+)", status)
            assert len(switches) == 2, "Share guard context-switch counters are missing"
            return observed, start, tuple(map(int, switches))

        def verify_fixture_neighbours(expected):
            entries = json.loads(server.succeed(neighbours, timeout=timedelta(seconds=5)))
            permanent = {
                (entry["dev"], entry["dst"]): entry.get("lladdr")
                for entry in entries if entry.get("state") == ["PERMANENT"]
            }
            assert all(permanent.get(key) == value for key, value in expected.items()), "Fixture neighbours did not stay fixed"

        try:
            server.wait_until_succeeds(
                f"{sessions} | jq -e '.sessions | type == \"object\" and length == 0' >/dev/null",
                timeout=timedelta(seconds=60),
            )

            # Fix the three VM peer mappings during the sample. Their dynamic
            # entries otherwise age on independent kernel clocks.
            entries = json.loads(server.succeed(neighbours, timeout=timedelta(seconds=5)))
            previous = {(entry["dev"], entry["dst"]): entry for entry in entries}
            expected = {}
            for peer, device, address, _ in SHARE_PEERS:
                peer_mac = peer.succeed("cat /sys/class/net/eth1/address", timeout=timedelta(seconds=5)).strip()
                assert re.fullmatch(r"[0-9a-f]{2}(:[0-9a-f]{2}){5}", peer_mac), "Invalid fixture peer address"
                expected[device, address] = peer_mac
                entry = previous.get((device, address), {})
                old_mac = entry.get("lladdr")
                assert old_mac is None or old_mac == peer_mac, "Fixture neighbour differs from its VM peer"
                if entry.get("state") == ["PERMANENT"]:
                    continue

                server.succeed(
                    f"ip neighbour replace {address} dev {device} lladdr {peer_mac} nud permanent",
                    timeout=timedelta(seconds=5),
                )
                pinned.append((device, address, old_mac))

            verify_fixture_neighbours(expected)
            server.succeed("journalctl --sync", timeout=timedelta(seconds=10))
            server.wait_until_succeeds(
                f"{neighbours} | jq -e 'all(.[]; (.state | length > 0) and "
                'all(.state[]; IN("STALE", "PERMANENT", "NOARP", "FAILED")))\' >/dev/null && '
                f"{ALLOWED} && {photos} && systemctl is-active --quiet samba-smbd.service && "
                f"! grep -shExq 'share-names|share-anchor' /proc/{pid}/task/*/comm && "
                f"grep -Exq 'do_epoll_wait|ep_poll' /proc/{pid}/wchan",
                timeout=timedelta(seconds=15),
            )
            sources_before = server.succeed(wake_sources, timeout=timedelta(seconds=5)).strip()
            sample_start, started, before = guard_sample()
            server.sleep(30)
            sample_end, ended, after = guard_sample()
            sample_window = f"--since=@{quote(sample_start)} --until=@{quote(sample_end)}"
            assert guard_pid() == pid and ended == started, "Share guard restarted during the idle sample"
            verify_fixture_neighbours(expected)
            server.succeed(f"{ALLOWED} && {photos} && systemctl is-active --quiet samba-smbd.service")
            rss = server.succeed(f"grep VmRSS /proc/{pid}/status").strip()
            voluntary, involuntary = (end - start for start, end in zip(before, after, strict=True))
            print(f"guard idle context switches in 30 s: {voluntary} voluntary, {involuntary} involuntary; {rss}")
            assert voluntary == 0 and involuntary == 0, "the idle guard woke up"
            publication_before_restore = server.succeed(
                f"stat -c '%i:%y' {ALLOWED_STATE}", timeout=timedelta(seconds=5)
            ).strip()
        except Exception:
            if sources_before:
                print(f"Guard timers and eventfds before sample:\n{sources_before}")
            journal = f"journalctl -b {sample_window} -o json --no-pager"
            count_records = quote(
                '{records: length, relevant: (map(select(.MESSAGE | strings | contains($marker))) | length)}'
            )
            count_audits = quote(
                SAMBA_AUTH_BODY
                + '{records: length, relevant: (map(select(.MESSAGE | samba_auth_body)) | length)}'
            )
            evidence = (
                ("SMB sessions", f"{sessions} | jq '.sessions | length'"),
                ("Neighbour states by device", f"{neighbours} | jq -c '[.[] | {{dev, state}}] | group_by(.) | map(.[0] + {{count: length}})'"),
                ("Guard wait and counters", f"cat /proc/{pid}/wchan; grep -E '^(State|Threads|.*ctxt_switches):' /proc/{pid}/status"),
                ("Guard timers and eventfds after sample", wake_sources),
                ("Samba journal records", f"{journal} _SYSTEMD_UNIT=samba-smbd.service | jq -sc {count_audits}"),
                ("Kernel journal records", f"{journal} _TRANSPORT=kernel | jq -sc --arg marker 'stilra-share refused: ' {count_records}"),
            )
            for label, command in evidence:
                try:
                    status, summary = server.execute(command, timeout=timedelta(seconds=5))
                    print(f"{label} (exit {status}) {summary.strip()}")
                except Exception as error:
                    print(f"Could not collect {label} ({type(error).__name__})")
            raise
        finally:
            for device, address, old_mac in pinned:
                if old_mac is None:
                    cmd = f"ip neighbour del {address} dev {device}"
                else:
                    # Resume ordinary neighbour discovery without certifying reachability.
                    cmd = f"ip neighbour replace {address} dev {device} lladdr {old_mac} nud stale"
                server.succeed(cmd, timeout=timedelta(seconds=5))

    with subtest("the trusted LAN is ready after restoring dynamic neighbours"):
        _, interface, gateway, _ = SHARE_PEERS[0]
        # A STALE gateway cannot identify a private Ethernet network. Let the
        # server resolve it normally, then observe the guard's published policy.
        gateway_ready = (
            f"ip -j neighbour show to {gateway} dev {interface} | "
            "jq -e 'any(.[]; any(.state[]?; IN(\"REACHABLE\", \"PERMANENT\")))' >/dev/null"
        )
        checks = {
            "LAN probe": f"ping -n -c1 -W1 -I {interface} {gateway} >/dev/null 2>&1",
            "LAN gateway": gateway_ready,
        }
        if any((device, address) == (interface, gateway) for device, address, _ in pinned):
            checks["Share guard publication"] = (
                f"current=$(stat -c '%i:%y' {ALLOWED_STATE}) && "
                f'test "$current" != {quote(publication_before_restore)}'
            )
        photos_on_lan = 'any(.shares.photos[]?; . == ["eth1", "192.168.1.0", 24])'
        checks.update({
            "Share LAN policy": f"jq -e {quote(photos_on_lan)} {ALLOWED_STATE} >/dev/null",
            "Share firewall": ALLOWED,
            "Samba service": "systemctl is-active --quiet samba-smbd.service",
            "Share guard service": "systemctl is-active --quiet stilra-share-guard.service",
        })
        try:
            server.wait_until_succeeds(" && ".join(checks.values()), timeout=timedelta(seconds=30))
        except Exception:
            for label, command in checks.items():
                try:
                    status, _ = server.execute(command, timeout=timedelta(seconds=5))
                    print(f"{label} ready={status == 0}")
                except Exception as error:
                    print(f"Could not check {label} ({type(error).__name__})")
            raise

    with subtest("two lockouts within a day disable the person and ban the sources"):
        _, _, lan_peer, _ = SHARE_PEERS[0]
        server.succeed("date -s '+61 minutes'")
        observed_since = lockout_observation_time()
        for _ in range(5):
            lan.fail(smb(lan, anna, "wrong"))
        wait_for_samba_lockout(anna, observed_since)
        server.wait_until_succeeds(
            "grep -l 'Sign-in paused' /run/stilra-share-guard/notify/1000/*.json"
        )
        server.succeed(f"pdbedit -z -c '[]' -u {anna}")
        server.succeed("date -s '+61 minutes'")
        repeat_since = lockout_observation_time()
        for _ in range(5):
            lan.fail(smb(lan, anna, "wrong"))
        try:
            server.wait_until_succeeds(
                "grep -l 'is blocked' /run/stilra-share-guard/notify/1000/*.json"
            )
        except Exception:
            repeat_until = lockout_observation_time()
            try:
                print(
                    f"Samba repeat lockout account state {json.dumps(samba_account_state(anna))}"
                )
                events = samba_lockout_events(anna, repeat_since, repeat_until)
                print(f"Share repeat lockout event counts {json.dumps(events)}")
            except Exception as error:
                print(f"Could not collect repeat lockout diagnostics ({type(error).__name__})")
            print(
                f"Share source state after repeat lockout {json.dumps(source_ban_state(lan_peer))}"
            )
            source_events = source_ban_events(lan_peer, repeat_since, repeat_until)
            print(f"Share source events during repeat lockout {json.dumps(source_events)}")
            raise
        server.succeed(
            f"jq -e '.[] | select(.account == \"{anna}\") | .disabled' "
            "/var/lib/stilra-samba/people.json"
        )
        server.wait_until_succeeds("nft list set inet nixos-fw stilra-ban4 | grep -q 192.168.1.1")

    with subtest("brute force with random names blocks, then bans, the source"):
        _, _, source_peer, _ = SHARE_PEERS[1]
        block_since = lockout_observation_time()
        for index in range(10):
            lan2.fail(smb(lan2, f"user{index}", "wrong"))
        try:
            server.wait_until_succeeds("nft list set inet nixos-fw stilra-ban4 | grep -q 192.168.1.3")
        except Exception:
            block_until = lockout_observation_time()
            state = source_ban_state(source_peer)
            events = source_ban_events(source_peer, block_since, block_until)
            print(f"Share source state after block wait {json.dumps(state)}")
            print(f"Share source initial events {json.dumps(events)}")
            raise

        block_until = lockout_observation_time()
        state_after_block = source_ban_state(source_peer)
        server.succeed(
            "nft flush set inet nixos-fw stilra-ban4 && nft flush set inet nixos-fw stilra-banmac"
        )
        server.succeed("date -s '+2 hours'")
        repeat_since = lockout_observation_time()
        for index in range(10):
            lan2.fail(smb(lan2, f"user{index}", "wrong"))
        try:
            server.wait_until_succeeds(
                "jq -e '.banned[] | select(.reason == \"source\")' /var/lib/stilra-samba/bans.json"
            )
        except Exception:
            repeat_until = lockout_observation_time()
            state_after_repeat = source_ban_state(source_peer)
            print(f"Share source state after block {json.dumps(state_after_block)}")
            print(f"Share source state after repeat {json.dumps(state_after_repeat)}")
            windows = (("initial", block_since, block_until), ("repeat", repeat_since, repeat_until))
            for phase, since, until in windows:
                events = source_ban_events(source_peer, since, until)
                print(f"Share source {phase} events {json.dumps(events)}")
            raise

    with subtest("bans survive a reboot"):
        lan2_mac = lan2.succeed("cat /sys/class/net/eth1/address").strip()
        assert re.fullmatch(r"[0-9a-f]{2}(:[0-9a-f]{2}){5}", lan2_mac), "Invalid lan2 MAC address"
        server.shutdown()
        server.start()
        server.wait_for_unit("multi-user.target")
        wait_for_share_networks()
        server.wait_for_unit("stilra-share-guard.service")
        server.wait_until_succeeds(
            f"nft list set inet nixos-fw stilra-banmac | grep -Fqi {quote(lan2_mac)}"
        )
        ban4 = server.succeed("nft list set inet nixos-fw stilra-ban4")
        assert "192.168.1.3" not in ban4, ban4
        lan2.fail(smb(lan2, anna, anna_password) + " --timeout=5")

    with subtest("a user's listener on ZeroTier's port never gets the token"):
        server.succeed(
            "mkdir -p /var/lib/zerotier-one && "
            "echo secrettoken > /var/lib/zerotier-one/authtoken.secret"
        )
        server.succeed(
            "cat <<'EOF' > /tmp/fake-zt.pl\n"
            "use strict;\n"
            "use warnings;\n"
            "use IO::Socket::INET;\n"
            "my $s = IO::Socket::INET->new(\n"
            "    LocalAddr => '127.0.0.1:9993',\n"
            "    Listen => 1,\n"
            "    ReuseAddr => 1,\n"
            ") or die $!;\n"
            "my $c = $s->accept or die $!;\n"
            "$| = 1;\n"
            "while (my $line = <$c>) { print $line; last if $line !~ /\\S/; }\n"
            "EOF\n"
            "chmod 0644 /tmp/fake-zt.pl"
        )
        server.succeed(
            "systemd-run --uid=alice --unit=fake-zt -p StandardOutput=file:/tmp/zt-seen "
            "perl /tmp/fake-zt.pl"
        )
        try:
            server.wait_until_succeeds("ss -ltn | grep -q 127.0.0.1:9993")
        except Exception:
            try:
                _, status = server.execute(
                    "systemctl is-active fake-zt.service || true; "
                    "systemctl show -p Result,ExecMainStatus fake-zt.service",
                    timeout=timedelta(seconds=5),
                )
                print(f"fake-zt listener state:\n{status.strip()}")
            except Exception as error:
                print(f"Could not collect fake-zt diagnostics ({type(error).__name__})")
            raise
        server.succeed("systemctl restart stilra-share-guard.service")
        server.wait_for_unit("stilra-share-guard.service")
        server.succeed("sleep 5; ! grep -q secrettoken /tmp/zt-seen 2>/dev/null")
        server.succeed("systemctl stop fake-zt.service || true")
        server.succeed("rm -f /tmp/fake-zt.pl")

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

    with subtest("withdrawing the last share stops both and empties the sets"):
        dora, _ = helper("add", "Dora", FOLDER).split()
        change(None, ["Photos", dora, "", "private"])
        server.wait_for_unit("samba-smbd.service")
        server.wait_until_succeeds(ALLOWED)
        helper("restrict", "withdraw", FOLDER)
        server.wait_until_fails("systemctl is-active samba-smbd.service")
        server.fail("systemctl is-active stilra-share-guard.service")
        server.fail("test -e /var/lib/stilra-samba/active")
        server.fail(f"pdbedit -L -u {dora}")
        assert "192.168.1.0/24" not in sets()
  '';
}
