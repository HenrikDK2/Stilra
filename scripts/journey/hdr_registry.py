"""The HDR journey cases, by name."""

import hdr_auto
import hdr_brightness
import hdr_banner
import hdr_card
import hdr_cases
import hdr_content
import hdr_cursor
import hdr_ddc
import hdr_dither
import hdr_identity
import hdr_metadata
import hdr_monitor
import hdr_parity
import hdr_report

HDR_CASES = {
    "hdr-auto": hdr_auto.hdr_auto,
    "hdr-switch": hdr_cases.switch,
    "hdr-sdr-match": hdr_report.sdr_match_case,
    "hdr-content": hdr_content.hdr_content,
    "hdr-card": hdr_card.card,
    "hdr-parity": hdr_parity.parity,
    "hdr-cursor": hdr_cursor.hdr_cursor,
    "hdr-banner": hdr_banner.hdr_banner,
    "hdr-identity": hdr_identity.hdr_identity,
    "hdr-metadata": hdr_metadata.hdr_metadata,
    "hdr-monitor": hdr_monitor.hdr_monitor,
    "hdr-ddc": hdr_ddc.hdr_ddc,
    "hdr-dither": hdr_dither.hdr_dither,
    "hdr-brightness": hdr_brightness.hdr_brightness,
}
