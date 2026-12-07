"""Read versioned profiler evidence independently of Chrome trace exports."""

import json

SCHEMA_VERSION = 1
CLOCK_DOMAIN = "linux-clock-monotonic"
LOSS_FIELDS = ("dropped", "overwritten", "lane_exhausted")


def read_sidecar(path, capture_id, boot_id):
    with path.open() as stream:
        document = json.load(stream)

    if not isinstance(document, dict):
        raise ValueError(f"{path}: expected an evidence object")

    if (
        type(document.get("schema_version")) is not int
        or document["schema_version"] != SCHEMA_VERSION
    ):
        raise ValueError(f"{path}: unsupported schema_version")

    for key, expected in (
        ("clock_domain", CLOCK_DOMAIN),
        ("capture_id", capture_id),
        ("boot_id", boot_id),
    ):
        if not expected or document.get(key) != expected:
            raise ValueError(f"{path}: incompatible {key}")

    if (
        not isinstance(document.get("source"), str)
        or not isinstance(document.get("coverage"), dict)
        or not isinstance(document.get("records"), list)
    ):
        raise ValueError(f"{path}: invalid evidence envelope")

    return document


def complete(coverage):
    loss = coverage.get("loss", {})
    return (
        coverage.get("status") == "complete"
        and isinstance(loss, dict)
        and all(type(loss.get(field)) is int and loss[field] == 0 for field in LOSS_FIELDS)
    )
