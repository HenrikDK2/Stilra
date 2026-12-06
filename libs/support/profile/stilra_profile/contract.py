"""Read versioned profiler evidence independently of Chrome trace exports."""

import json

SCHEMA_VERSION = 1
CLOCK_DOMAIN = "linux-clock-monotonic"
LOSS_FIELDS = ("dropped", "overwritten", "lane_exhausted")


def read_sidecar(path, capture_id, boot_id):
    with path.open() as stream:
        document = json.load(stream)

    if type(document.get("schema_version")) is not int or document["schema_version"] != SCHEMA_VERSION:
        raise ValueError(f"{path}: unsupported schema_version")

    for key, expected in (
        ("clock_domain", CLOCK_DOMAIN),
        ("capture_id", capture_id),
        ("boot_id", boot_id),
    ):
        if not expected or document.get(key) != expected:
            raise ValueError(f"{path}: incompatible {key}")

    return document


def complete(coverage):
    loss = coverage.get("loss", {})
    return coverage.get("status") == "complete" and all(
        type(loss.get(field)) is int and loss[field] == 0 for field in LOSS_FIELDS
    )
