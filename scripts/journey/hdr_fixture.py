"""Shared fixtures of the HDR journeys: the Samsung G9 EDID, the white of `hdr status`, the log."""

import re

from hdr_sdr_match import edid

ID = "SAM-0000-WM-1"


def g9_edid():
    """The HDR fixture EDID as a Samsung C49G95T: manufacturer SAM, name descriptor."""
    raw = bytearray(edid())
    raw[8:10] = bytes([0x4C, 0x2D])
    raw[0x36 : 0x36 + 18] = bytes([0, 0, 0, 0xFC, 0]) + b"C49G95T\n     "
    raw[127] = -sum(raw[:127]) & 255

    return bytes(raw)


def whites(desktop):
    status = desktop.run("stilra", "hdr", "status").decode()
    match = re.search(r"(\d+) nits \(source (\w+)\)", status)
    assert match, status

    return int(match.group(1)), match.group(2)


def log(desktop):
    return desktop.log.read_text(errors="replace")
