"""Publish allowlisted fields from administrator-supplied offline directories."""

import ipaddress
import json
import os
import re
import stat
import sys
import tempfile
import time
from pathlib import Path

MAX_INPUT = 8 * 1024 * 1024
MAX_OUTPUT = 1024 * 1024


def checked(condition):
    if not condition:
        raise ValueError("Invalid member directory")


def array(value):
    checked(isinstance(value, list))
    return value


def identifier(value, size):
    checked(isinstance(value, str) and re.fullmatch(f"[a-fA-F0-9]{{{size}}}", value))
    return value.lower()


def fields(record, provider):
    if provider == "central":
        checked(record["status"] in ("authorized", "not_authorized", "rejected"))
        if record["status"] != "authorized":
            return None
        addresses = array(record.get("ipv4Assignments", [])) + array(
            record.get("ipv6Assignments", [])
        )
        for field in ("ipAssignment6plane", "ipAssignmentRfc4193"):
            if record.get(field):
                addresses.append(record[field])
        return record["deviceId"], addresses

    if provider == "legacy":
        config = record["config"]
        if not config or config.get("authorized") is not True:
            return None
        device = record.get("nodeId") or config["id"]
        if config.get("id"):
            checked(identifier(config["id"], 10) == identifier(device, 10))
        return device, config.get("ipAssignments") or []

    checked(provider in ("controller", "manual"))
    if record.get("authorized") is not True:
        return None
    if provider == "controller":
        device = record.get("id") or record["address"]
        if record.get("address"):
            checked(identifier(record["address"], 10) == identifier(device, 10))
        return device, record.get("ipAssignments") or []
    return record["deviceId"], record.get("addresses", [])


def snapshot(data, network, provider, modified):
    updated = modified
    if provider == "manual":
        checked(identifier(data["networkId"], 16) == network)
        updated = data["updatedAt"]
        data = data["members"]
    checked(type(updated) is int and 0 < updated <= time.time())
    members = []
    seen = set()
    for record in array(data):
        checked(isinstance(record, dict))
        key = "nwid" if provider == "controller" else "networkId"
        if provider != "manual" or key in record:
            checked(identifier(record[key], 16) == network)
        if record.get("hidden"):
            continue
        selected = fields(record, provider)
        if selected is None:
            continue
        device, addresses = selected
        device = identifier(device, 10)
        checked(device not in seen)
        seen.add(device)
        ips = []
        for address in array(addresses):
            checked(isinstance(address, str) and "%" not in address)
            ips.append(str(ipaddress.ip_address(address)))
        member = {
            "deviceId": device,
            "authorized": True,
            "addresses": list(dict.fromkeys(ips)),
        }
        name = record.get("name")
        if isinstance(name, str) and name.isprintable() and name.strip():
            member["name"] = name.strip()
        members.append(member)
    result = {"networkId": network, "updatedAt": updated, "members": members}
    payload = json.dumps(result, ensure_ascii=False, separators=(",", ":")).encode()
    checked(len(payload) <= MAX_OUTPUT)
    return payload


def read_export(path, network, provider):
    with os.fdopen(
        os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb"
    ) as source:
        metadata = os.fstat(source.fileno())
        checked(stat.S_ISREG(metadata.st_mode) and metadata.st_size <= MAX_INPUT)
        raw = source.read(MAX_INPUT + 1)
        checked(len(raw) <= MAX_INPUT)
        return snapshot(json.loads(raw), network, provider, int(metadata.st_mtime))


def publish(path, payload):
    with tempfile.NamedTemporaryFile(dir=path.parent, delete=False) as output:
        temporary = Path(output.name)
        try:
            output.write(payload)
            output.flush()
            os.fchmod(output.fileno(), 0o640)
            temporary.replace(path)
        finally:
            temporary.unlink(missing_ok=True)


def refresh(networks, source, output):
    failed = False
    for network, provider in networks.items():
        checked(identifier(network, 16) == network)
        path = output / f"{network}.json"
        try:
            payload = read_export(source / path.name, network, provider)
        except FileNotFoundError:
            path.unlink(missing_ok=True)
            continue
        except (
            OSError,
            ValueError,
            TypeError,
            KeyError,
            AttributeError,
            RecursionError,
        ):
            path.unlink(missing_ok=True)
            failed = True
            continue
        publish(path, payload)
    return not failed


if __name__ == "__main__":
    formats, imports, destination = map(Path, sys.argv[1:])
    if not refresh(json.loads(formats.read_text()), imports, destination):
        sys.exit(
            "Invalid or unreadable ZeroTier export. Check format, size and network ID."
        )
