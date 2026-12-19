fn probe_iptables_rule(rule: &str) -> bool {
    let script = format!(
        "printf '*filter\n:t - [0:0]\n{rule}\nCOMMIT\n' | iptables-restore >/dev/null 2>&1"
    );
    std::process::Command::new("unshare")
        .args(["-rn", "sh", "-c", &script])
        .status()
        .is_ok_and(|s| s.success())
}

#[test]
fn share_guard_nix_iptables_reload_is_atomic_without_fail_open_window() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../nix/modules/share-guard.nix");
    let nix = std::fs::read_to_string(&path).expect("read nix/modules/share-guard.nix");
    let start = nix
        .find("iptablesCommands = ''")
        .expect("iptablesCommands block");
    let body = &nix[start..];
    let end = body.find("\n  '';").expect("end of iptablesCommands");
    let block = &body[..end];

    // Must apply rules atomically via iptables-restore / ip6tables-restore --noflush
    // with jump deletion and insertion in the same COMMIT transaction.
    assert!(block.contains("iptables-restore"));
    assert!(block.contains("ip6tables-restore"));
    assert!(block.contains("$restore -w --noflush"));
    assert!(block.contains(":stilra-share - [0:0]"));
    assert!(block.contains("''${deletes}-I INPUT 1 -p tcp --dport 445 -j stilra-share"));
    assert!(block.contains("COMMIT"));
    assert!(!block.contains("-F stilra-share"));
    assert!(!block.contains("-D INPUT \"$idx\""));
    assert!(!block.contains("2>/dev/null || true"));

    // Simulate Nix indented-string evaluation: strip 4-space common indent,
    // unescape `''$` -> `$`, and stub `${ipset}` to `true`.
    let shell_body: String = block
        .lines()
        .skip(1)
        .map(|l| l.strip_prefix("    ").unwrap_or(l))
        .collect::<Vec<_>>()
        .join("\n")
        .replace("''$", "$")
        .replace("${ipset}", "true");
    let syntax = std::process::Command::new("sh")
        .args(["-n", "-c", &shell_body])
        .output()
        .expect("run sh -n");
    assert!(
        syntax.status.success(),
        "shell syntax error: {}",
        String::from_utf8_lossy(&syntax.stderr)
    );

    let probe = std::process::Command::new("unshare")
        .args([
            "-rn",
            "sh",
            "-c",
            "command -v iptables-restore >/dev/null && command -v ip6tables-restore >/dev/null",
        ])
        .status();
    if !matches!(probe, Ok(s) if s.success()) {
        assert!(
            std::env::var_os("STILRA_REQUIRE_NFT").is_none(),
            "iptables-restore needs namespaces"
        );
        return;
    }

    let has_ipset = std::process::Command::new("sh")
        .args(["-c", "command -v ipset >/dev/null"])
        .status()
        .is_ok_and(|s| s.success());
    let has_hashlimit = probe_iptables_rule(
        "-A t -m hashlimit --hashlimit-above 30/min --hashlimit-burst 30 --hashlimit-mode srcip --hashlimit-name probe -j DROP",
    );
    let has_limit_log = probe_iptables_rule(
        "-A t -m limit --limit 10/min --limit-burst 5 -j LOG --log-prefix \"p: \" --log-level 6",
    );
    let runnable = shell_body
        .lines()
        .filter(|l| has_ipset || !l.contains("-m set --match-set"))
        .filter(|l| has_hashlimit || !l.contains("-m hashlimit"))
        .filter(|l| has_limit_log || !l.contains("-j LOG"))
        .collect::<Vec<_>>()
        .join("\n");
    let harness = format!(
        "set -e\n\
         iptables -w -A INPUT -i lo -j ACCEPT\n\
         ip6tables -w -A INPUT -i lo -j ACCEPT\n\
         {runnable}\n\
         {runnable}\n\
         iptables -w -S INPUT\n\
         ip6tables -w -S INPUT\n"
    );
    let out = std::process::Command::new("unshare")
        .args(["-rn", "sh", "-c", &harness])
        .output()
        .expect("run extracted iptablesCommands in netns");
    assert!(
        out.status.success(),
        "extracted iptablesCommands failed in netns: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert_eq!(
        stdout
            .lines()
            .filter(|l| *l == "-A INPUT -p tcp -m tcp --dport 445 -j stilra-share")
            .count(),
        2
    );
}
