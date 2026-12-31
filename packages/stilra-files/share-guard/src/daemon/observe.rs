//! Current links from NetworkManager and the local ZeroTier service.
use std::{collections::BTreeMap, net::IpAddr};
use stilra_json::{Value, parse};
use stilra_network_api::{ActiveNetworks, Kind};
use stilra_samba_admin::{
    Network,
    reach::{Kind as Reach, Reachable},
};
use stilra_share_guard::{
    local_api::{self, Networks},
    pairs::{Link, Observed, Prefix, Share},
};

/// A joined ZeroTier network with its interface and addresses.
pub struct Joined {
    pub id: u64,
    pub name: String,
    /// This computer's addresses on the network.
    pub addresses: Vec<IpAddr>,
    pub link: Link,
}

fn prefix(text: &str) -> Option<Prefix> {
    let (ip, length) = text.split_once('/')?;
    Prefix::new(ip.parse::<IpAddr>().ok()?, length.parse().ok()?)
}

fn joined(row: &Value) -> Option<Joined> {
    if row.get("status").as_str()? != "OK" {
        return None;
    }
    let id = u64::from_str_radix(row.get("id").as_str()?, 16).ok()?;
    let prefixes = row
        .get("assignedAddresses")
        .items()
        .iter()
        .filter_map(|a| prefix(a.as_str()?))
        .collect();
    let addresses = row
        .get("assignedAddresses")
        .items()
        .iter()
        .filter_map(|a| a.as_str()?.split_once('/')?.0.parse().ok())
        .collect();
    let interface = row.get("portDeviceName").as_str()?;
    // Only a ZeroTier tap can carry a private ZeroTier link.
    local_api::tap(interface).then_some(())?;
    Some(Joined {
        id,
        name: row.get("name").as_str().unwrap_or_default().into(),
        addresses,
        link: Link {
            interface: interface.into(),
            network: Some(Network::ZeroTier(id)),
            zerotier_private: row.get("type").as_str() == Some("PRIVATE"),
            prefixes,
        },
    })
}

pub fn parse_networks(body: &[u8]) -> Option<Vec<Joined>> {
    let Ok(Value::List(rows)) = parse(body) else {
        return None;
    };
    Some(rows.iter().filter_map(joined).collect())
}

/// `None` when ZeroTier answers but cannot be read: its links stay closed.
/// No service, no token or an unverified listener means no ZeroTier networks.
pub fn zerotier() -> Option<Vec<Joined>> {
    match local_api::networks() {
        Networks::Absent => Some(Vec::new()),
        Networks::Unreadable => None,
        Networks::Listed(body) => parse_networks(&body),
    }
}

/// What owners see of the networks: names, addresses and reached shares.
pub fn reach(
    active: &ActiveNetworks,
    joined: Option<&[Joined]>,
    shares: &[Share<'_>],
    allowed: &stilra_share_guard::runtime::Allowed,
) -> Vec<Reachable> {
    // The guard uses Samba's lowercase keys. Owner views match configured names.
    let names: BTreeMap<_, _> = shares
        .iter()
        .map(|share| (share.name.to_lowercase(), share.name))
        .collect();
    let reachable_shares = |interface: &str| -> Vec<String> {
        allowed
            .shares
            .iter()
            .filter(|(_, pairs)| pairs.iter().any(|p| p.interface == interface))
            .filter_map(|(key, _)| names.get(key).copied().map(str::to_owned))
            .collect()
    };
    let mut list: Vec<Reachable> = active
        .known()
        .unwrap_or_default()
        .iter()
        .filter(|c| matches!(c.kind, Kind::Wifi | Kind::Ethernet) && !c.tunnel)
        .filter_map(|c| {
            let interface = c.interface.clone()?;
            Some(Reachable {
                kind: if c.kind == Kind::Wifi {
                    Reach::Wifi
                } else {
                    Reach::Ethernet
                },
                network: c.identity().and_then(|i| Network::parse(&i.key())),
                name: c.name.clone(),
                shares: reachable_shares(&interface),
                interface,
                addresses: c.addresses.clone(),
                zerotier_private: None,
            })
        })
        .collect();
    list.extend(joined.unwrap_or_default().iter().map(|j| Reachable {
        kind: Reach::ZeroTier,
        network: Some(Network::ZeroTier(j.id)),
        name: j.name.clone(),
        interface: j.link.interface.clone(),
        addresses: j.addresses.clone(),
        zerotier_private: Some(j.link.zerotier_private),
        shares: reachable_shares(&j.link.interface),
    }));
    list
}

/// NetworkManager's Wi-Fi and Ethernet links, plus joined ZeroTier networks.
pub fn observed(active: &ActiveNetworks, joined: Option<&[Joined]>) -> Observed {
    let Some(connections) = active.known() else {
        return Observed::Unknown;
    };
    let mut links: Vec<Link> = connections
        .iter()
        .filter(|c| matches!(c.kind, Kind::Wifi | Kind::Ethernet) && !c.tunnel)
        .filter_map(|c| {
            Some(Link {
                interface: c.interface.clone()?,
                network: c.identity().and_then(|i| Network::parse(&i.key())),
                zerotier_private: false,
                prefixes: c
                    .prefixes
                    .iter()
                    .filter_map(|p| Prefix::new(p.network(), p.bits()))
                    .collect(),
            })
        })
        .collect();
    links.extend(joined.unwrap_or_default().iter().map(|j| j.link.clone()));
    Observed::Known(links)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests assert via unwrap")]

    use super::*;

    #[test]
    fn reachable_shares_keep_the_configured_names_for_each_owner() {
        use stilra_samba_admin::{Availability, view};
        use stilra_share_guard::{pairs, runtime::Allowed};

        let joined = [Joined {
            id: 1,
            name: "Home".into(),
            addresses: vec!["192.0.2.2".parse().unwrap()],
            link: Link {
                interface: "zt0".into(),
                network: Some(Network::ZeroTier(1)),
                zerotier_private: true,
                prefixes: vec![prefix("192.0.2.2/24").unwrap()],
            },
        }];
        let shares = [("Photos", 1000), ("Trips", 1001)].map(|(name, owner)| Share {
            name,
            owner,
            available: &Availability::All,
        });
        let active = ActiveNetworks::Known(Vec::new());
        let allowed = Allowed {
            shares: pairs::allowed(&shares, &BTreeMap::new(), &observed(&active, Some(&joined))),
            ..Allowed::default()
        };
        assert!(allowed.shares.contains_key("photos"));
        let state = view::State {
            networks: Some(reach(&active, Some(&joined), &shares, &allowed)),
            shares: shares
                .iter()
                .map(|s| (s.name.to_owned(), s.owner))
                .collect(),
            ..view::State::default()
        };
        assert_eq!(
            view::View::of(1000, &state).networks.unwrap()[0].shares,
            ["Photos"]
        );
        assert_eq!(
            view::View::of(1001, &state).networks.unwrap()[0].shares,
            ["Trips"]
        );
    }

    #[test]
    fn only_running_zerotier_networks_with_their_type() {
        let body = br#"[
            {"id":"8056c2e21c000001","status":"OK","type":"PRIVATE","portDeviceName":"ztabc","assignedAddresses":["10.147.17.5/24","fd80:56c2:e21c::1/88"]},
            {"id":"8056c2e21c000002","status":"OK","type":"PUBLIC","portDeviceName":"ztdef","assignedAddresses":["10.9.0.2/16"]},
            {"id":"8056c2e21c000003","status":"ACCESS_DENIED","type":"PRIVATE","portDeviceName":"ztghi","assignedAddresses":[]}
        ]"#;
        let networks = parse_networks(body).unwrap();
        assert_eq!(networks.len(), 2);
        assert!(networks[0].link.zerotier_private);
        assert_eq!(networks[0].addresses[0].to_string(), "10.147.17.5");
        assert_eq!(networks[0].link.prefixes.len(), 2);
        assert_eq!(
            networks[0].link.prefixes[0].address.to_string(),
            "10.147.17.0"
        );
        assert!(!networks[1].link.zerotier_private);
        assert!(parse_networks(b"{}").is_none());
        let fake = br#"[{"id":"8056c2e21c000001","status":"OK","type":"PRIVATE","portDeviceName":"wlp2s0","assignedAddresses":["192.168.1.5/24"]}]"#;
        assert!(parse_networks(fake).unwrap().is_empty());
        assert_eq!(
            observed(&ActiveNetworks::Unknown, Some(&networks)),
            Observed::Unknown
        );
    }
}
