//! Gateway neighbour probing for Ethernet identity resolution.

/// One datagram makes the kernel resolve a gateway that has no neighbour
/// entry yet; the resulting neighbour event triggers a refresh. Each gateway
/// is probed once until the links change again.
pub(super) fn probe_gateways(
    active: &stilra_network_api::ActiveNetworks,
    probed: &mut std::collections::BTreeSet<std::net::IpAddr>,
) {
    for connection in active.known().unwrap_or_default() {
        for gateway in connection.gateways.iter().filter(|g| g.mac.is_none()) {
            if !probed.insert(gateway.ip) {
                continue;
            }
            let target = match gateway.ip {
                // A link-local router is only reachable through its interface.
                std::net::IpAddr::V6(v6) if v6.is_unicast_link_local() => {
                    let Some(scope) = connection.interface.as_deref().and_then(index) else {
                        continue;
                    };
                    std::net::SocketAddrV6::new(v6, 9, 0, scope).into()
                }
                ip => std::net::SocketAddr::new(ip, 9),
            };
            let bind = if target.is_ipv4() {
                "0.0.0.0:0"
            } else {
                "[::]:0"
            };

            if let Ok(socket) = std::net::UdpSocket::bind(bind)
                && let Err(error) = socket.send_to(&[], target)
            {
                stilra_log::debug!(
                    "gateway",
                    error = error,
                    "gateway neighbour probe send failed"
                );
            }
        }
    }
}

fn index(interface: &str) -> Option<u32> {
    let path = std::path::Path::new("/sys/class/net")
        .join(interface)
        .join("ifindex");
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}
