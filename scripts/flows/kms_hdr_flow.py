"""Device-free KMS dry run with a synthetic Samsung-like PQ sink."""

from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory


def edid(hdr):
    base = bytearray(128)
    base[:10] = bytes.fromhex("00ffffffffffff004c2d")
    base[18:20] = bytes([1, 4])
    base[126] = int(hdr)
    base[127] = -sum(base) % 256

    if not hdr:
        return base

    cta = bytearray(128)
    # CTA luminance code 139 gives 1015.24 nits. Minimum code 1 gives
    # 0.000156 nits, rounded to two units in the HDMI mastering payload.
    cta[:11] = bytes([2, 3, 11, 0, 0xE6, 6, 4, 1, 139, 0, 1])
    cta[127] = -sum(cta) % 256

    return base + cta


def run(wm):
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        config = root / "config"
        config.write_text("")
        (root / "edid").write_bytes(edid(True))
        props = "formats XR24 XR30\nHDR_OUTPUT_METADATA 41 17\nColorspace 42 3 BT2020_RGB 9\nmax_bpc 43 12 8 12\n"
        snapshot = root / "properties"
        snapshot.write_text(props)

        def plan():
            return subprocess.check_output(
                [
                    wm,
                    "--backend",
                    "kms",
                    "--dry-run",
                    "--renderer",
                    "vulkan",
                    "--hdr",
                    "on",
                    "--config",
                    config,
                    "--kms-snapshot",
                    root,
                ],
                text=True,
            ).splitlines()

        # Type 0, PQ/type 1, RGB and D65 in 1/50000 units, then four
        # luminances and two ABI pad bytes. MaxCLL and MaxFALL unknown.
        prefix = "HDR_OUTPUT_METADATA id=41 blob=000000000200488a08393421aa9b9619fc08133d4240"
        result = plan()
        assert result == [
            "format=XR30",
            prefix + "f7030200000000000000",
            "Colorspace id=42 value=9",
            "max bpc id=43 value=10",
            "on HDR rejection: format=XR24",
            "retry: HDR_OUTPUT_METADATA id=41 value=0",
            "retry: Colorspace id=42 value=0",
            "retry: max bpc id=43 value=8",
            "restore: HDR_OUTPUT_METADATA id=41 value=17",
            "restore: Colorspace id=42 value=3",
            "restore: max bpc id=43 value=12",
        ], result

        snapshot.write_text(props.replace("XR24 XR30", "XR30"))
        assert "on HDR rejection: format=XR30" in plan()
        snapshot.write_text(props)

        config.write_text("output {\n reference-white = 203\n peak = 800\n min = 0.005\n}\n")
        assert prefix + "20033200000000000000" in plan()

        for before, after, reason in [
            ("HDR_OUTPUT_METADATA 41 17\n", "", "missing HDR_OUTPUT_METADATA"),
            (" XR30", "", "no XR30 primary plane format"),
            ("8 12", "8 8", "max bpc lacks 10 bpc"),
        ]:
            snapshot.write_text(props.replace(before, after))
            result = plan()
            assert {"format=XR24", "SDR fallback: " + reason} <= set(result), result

        snapshot.write_text(props)
        (root / "edid").write_bytes(edid(False))
        assert "SDR fallback: no HDR EDID block" in plan()
