# Trusted networks for shares

Which networks a [shared folder](samba.md) is available on.

Only the connected network can be marked private. Marking records its routers, subnet and LLDP port and pins its HTTPS or SSH key; shares stay closed until that works (a notice if it never answers). Every 30 minutes the router proves the key: **Verified**.
Keyless routers are only **Recognized**. A different key or fingerprint keeps shares closed and asks you to re-trust the network; failures retry promptly. Older marks need two sightings ten minutes apart.

**Verified** means the key holder answered, not that you are home: relays to the real router (WAN or global-IPv6 management, a compromised home device), stolen keys and controlled routers pass. A spoofed ICMP refusal can record "no key"; an older mark may pin an impostor.
Elsewhere use private ZeroTier networks. Passwords always required.
