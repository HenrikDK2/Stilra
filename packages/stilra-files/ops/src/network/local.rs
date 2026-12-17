//! Match literal interface addresses without resolving or contacting advertised hosts.

use std::{
    collections::HashSet, fs, net::IpAddr, process::Command, sync::atomic::Ordering, time::Duration,
};

use super::Request;

#[derive(Default)]
pub(super) struct Local {
    addresses: HashSet<String>,
    hostname: String,
}

impl Local {
    pub(super) fn current(request: &Request) -> Self {
        let mut local = Self {
            hostname: fs::read_to_string("/proc/sys/kernel/hostname")
                .unwrap_or_default()
                .trim()
                .to_lowercase(),
            ..Self::default()
        };
        let mut command = Command::new("ip");
        command.args(["-o", "address", "show"]).env("LC_ALL", "C");
        if let Ok((status, bytes)) = stilra_sys_proc::process_output::run_timeout(
            command,
            Duration::from_secs(1),
            || request.stop.load(Ordering::Relaxed),
            1024 * 1024,
        ) && status.success()
        {
            local.add_interfaces(&String::from_utf8_lossy(&bytes));
        }
        local
    }

    fn add_interfaces(&mut self, output: &str) {
        for line in output.lines() {
            let mut fields = line.split_whitespace();
            let (Some(index), Some(name), Some("inet" | "inet6"), Some(cidr)) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            // Only the local address, never the point-to-point peer or broadcast.
            let address = cidr.split_once('/').map_or(cidr, |(ip, _)| ip);
            let Ok(ip) = address.parse::<IpAddr>() else {
                continue;
            };
            self.addresses.insert(ip.to_canonical().to_string());
            if ip.is_ipv6() {
                let name = name.split_once('@').map_or(name, |(name, _)| name);
                self.addresses.insert(format!("{ip}%{name}"));
                self.addresses
                    .insert(format!("{ip}%{}", index.trim_end_matches(':')));
            }
        }
    }

    pub(super) fn contains(&self, host: &str) -> bool {
        let host = host.trim_end_matches('.');
        let literal = host.trim_matches(['[', ']']);
        if let Ok(ip) = literal.parse::<IpAddr>() {
            let ip = ip.to_canonical();
            return ip.is_loopback() || self.addresses.contains(&ip.to_string());
        }
        self.addresses.contains(literal)
            || host == "localhost"
            || (!self.hostname.is_empty()
                && (host == self.hostname || host.strip_suffix(".local") == Some(&self.hostname)))
    }
}

#[cfg(test)]
mod tests {
    use super::Local;

    #[test]
    fn only_own_addresses_and_known_names_are_local() {
        let mut local = Local {
            hostname: "studio".into(),
            ..Local::default()
        };
        local.add_interfaces(concat!(
            "8: zt0    inet 10.1.2.138/24 brd 10.1.2.255 scope global zt0\n",
            "9: tun0   inet 192.0.2.2 peer 192.0.2.3/32 scope global tun0\n",
            "2: eth0@if9  inet6 fe80::7/64 scope link\n",
        ));
        for host in [
            "10.1.2.138",
            "192.0.2.2",
            "127.0.0.1",
            "[::1]",
            "[::ffff:10.1.2.138]",
            "[fe80::7%eth0]",
            "[fe80::7%2]",
            "studio",
            "studio.local.",
            "localhost",
        ] {
            assert!(local.contains(host), "{host}");
        }
        for host in [
            "10.1.2.45",
            "10.1.2.255",
            "192.0.2.3",
            "studio.example",
            "other.local",
            "[fe80::6%eth0]",
            "[fe80::7%eth1]",
        ] {
            assert!(!local.contains(host), "{host}");
        }
    }
}
