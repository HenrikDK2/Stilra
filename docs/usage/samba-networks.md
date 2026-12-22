# Trusted networks for shares

Which networks a [shared folder](samba.md) is available on. Passwords are always required.

Only the connected network can be marked private. Marking it records its routers, subnet and LLDP port, and pins the router's HTTPS or SSH key. Shares stay closed until that works; a notice appears if the router never answers. If the connection ends or ten minutes pass first, trust drops and you mark it again.

- **Verified:** the router proved its key, checked every 30 minutes.
- **Recognized:** the router has no key to prove.
- A different key or fingerprint keeps shares closed and asks you to trust the network again. Failures retry promptly.
- Older marks need two sightings ten minutes apart.

## Limits

**Verified** means the key holder answered, not that you are home. These still pass: relays to the real router (WAN or global-IPv6 management, a compromised home device), stolen keys and controlled routers. A spoofed ICMP refusal can record "no key"; an older mark may pin an impostor.

Away from home, use private ZeroTier networks.
