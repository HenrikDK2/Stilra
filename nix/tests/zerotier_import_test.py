"""Offline ZeroTier directory fixtures. Run from the checkout with unittest."""

import json
import os
import tempfile
import unittest
from pathlib import Path

from nix.zerotier_import import refresh, snapshot

NETWORK = "0123456789abcdef"
DEVICE = "0123456789"
IP = "192.0.2.1"
UPDATED = 1700000000


class Directory(unittest.TestCase):
    def test_only_authorized_virtual_fields_survive(self):
        for provider, row in {
            "central": {
                "deviceId": DEVICE,
                "networkId": NETWORK,
                "status": "authorized",
                "ipv4Assignments": [IP],
                "ipv6Assignments": ["2001:db8::1"],
                "ipAssignment6plane": "2001:db8::1",
                "ipAssignmentRfc4193": "2001:db8::2",
            },
            "legacy": {
                "id": NETWORK + "-" + DEVICE,
                "networkId": NETWORK,
                "config": {"id": DEVICE, "authorized": True, "ipAssignments": [IP]},
            },
            "controller": {
                "nwid": NETWORK,
                "id": DEVICE,
                "address": DEVICE,
                "authorized": True,
                "ipAssignments": [IP],
            },
        }.items():
            with self.subTest(provider):
                row.update(physicalAddress="private", identity="private", lastSeenIp="private")
                row["name"] = "Laptop"
                hidden = dict(row, hidden=True)
                denied = dict(
                    row, status="rejected", authorized=False, config={"authorized": False}
                )
                payload = snapshot([row, hidden, denied], NETWORK, provider, UPDATED)
                self.assertNotIn(b"private", payload)
                addresses = [IP]
                if provider == "central":
                    addresses.extend(["2001:db8::1", "2001:db8::2"])
                self.assertEqual(
                    json.loads(payload)["members"],
                    [
                        {
                            "deviceId": DEVICE,
                            "authorized": True,
                            "name": "Laptop",
                            "addresses": addresses,
                        }
                    ],
                )

    def test_manual_snapshot_and_replacement(self):
        with tempfile.TemporaryDirectory() as source, tempfile.TemporaryDirectory() as output:
            source, output = Path(source), Path(output)
            path = source / f"{NETWORK}.json"
            target = output / path.name
            networks = {NETWORK: "manual"}
            member = {"deviceId": DEVICE, "authorized": True, "addresses": []}
            data = {"networkId": NETWORK, "updatedAt": UPDATED, "members": [member]}
            path.write_text(json.dumps(data))
            self.assertTrue(refresh(networks, source, output))
            self.assertEqual(json.loads(target.read_text()), data)
            self.assertEqual(target.stat().st_mode & 0o777, 0o640)
            member["name"] = "New"
            replacement = source / "replacement"
            replacement.write_text(json.dumps(data))
            replacement.replace(path)
            self.assertTrue(refresh(networks, source, output))
            self.assertEqual(json.loads(target.read_text()), data)
            path.unlink()
            self.assertTrue(refresh(networks, source, output))
            self.assertFalse(target.exists())

    def test_preserve_export_age_and_withdraw_invalid_snapshots(self):
        with tempfile.TemporaryDirectory() as source, tempfile.TemporaryDirectory() as output:
            source, output = Path(source), Path(output)
            path = source / f"{NETWORK}.json"
            target = output / path.name
            networks = {NETWORK: "controller"}
            row = {"nwid": NETWORK, "authorized": True, "address": DEVICE}
            for invalid in [
                {DEVICE: 1},
                [row, row],
                [dict(row, nwid="f" * 16)],
                [dict(row, ipAssignments=["invalid"])],
            ]:
                path.write_text(json.dumps([row]))
                os.utime(path, (UPDATED, UPDATED))
                for _ in range(2):
                    self.assertTrue(refresh(networks, source, output))
                    self.assertEqual(json.loads(target.read_text())["updatedAt"], UPDATED)
                path.write_text(json.dumps(invalid))
                self.assertFalse(refresh(networks, source, output))
                self.assertFalse(target.exists())
