# ZeroTier member directory

To show other authorized devices, including offline ones, supply a complete administrator export for each network. Include the local device. The [panel](panel.md) shows a snapshot. It cannot infer current reachability or detect revocations until you replace or remove the file.

Without a usable export, **Observed addresses** reads the kernel neighbor
table for the connected ZeroTier interface identified by local status.
[Names and live data](zerotier-names.md) covers nicknames and refresh.
**Local cache** may be incomplete or stale. An empty list means no eligible
addresses were observed. Unavailable data means the interface or cache could
not be read. Cached addresses cannot establish membership, identity,
reachability or file sharing.

Copy a known Windows server’s virtual IPv4 address into **Enter address**
in [Files](files.md#network-shares) to browse its shares.

## NixOS

Enable the [panel and ZeroTier](nix.md#nixos). Choose an existing group trusted to read **all** configured directories. Readers also need local status access.

```nix
programs.stilra.zerotierDirectory = {
  group = "network-readers";
  networks."0123456789abcdef" = "central";
};
```

Rebuild, then have trusted administrator tooling replace `/var/lib/stilra-zerotier/0123456789abcdef.json` atomically. Use a root-owned file, mode 0600. Keep exports outside the Nix store. Preserve the export's modification time for provider arrays. The importer runs at boot and on directory changes without network access.

The service publishes IDs, names and virtual addresses under `/run/stilra-zerotier/members/` with the same filename. Removing the input withdraws that snapshot. Check `systemctl status stilra-zerotier-import.service` for rejected exports. Limits are 8 MiB input and 1 MiB output per network.

## Formats

Choose one format per lowercase network ID. These minimal examples show one device. Include a separate record for every member.

**central** accepts a New Central v2 member array.

```json
[{"networkId":"0123456789abcdef","deviceId":"0123456789","status":"authorized","name":"Laptop","ipv4Assignments":["192.0.2.1"]}]
```

**legacy** accepts a Legacy Central v1 member array.

```json
[{"networkId":"0123456789abcdef","nodeId":"0123456789","config":{"authorized":true,"ipAssignments":["192.0.2.1"]}}]
```

**controller** requires self-hosted member details. The revision index lacks authorization and addresses.

```json
[{"nwid":"0123456789abcdef","id":"0123456789","authorized":true,"ipAssignments":["192.0.2.1"]}]
```

**manual** uses Unix seconds for `updatedAt`. On other distributions, trusted tooling can publish this sanitized format directly in the runtime directory. Restrict directory and file access to the chosen group.

```json
{"networkId":"0123456789abcdef","updatedAt":1700000000,"members":[{"deviceId":"0123456789","name":"Laptop","authorized":true,"addresses":["192.0.2.1"]}]}
```
