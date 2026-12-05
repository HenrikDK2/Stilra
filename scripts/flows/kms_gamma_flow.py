"""Device-free KMS dry run of the planned SDR GAMMA_LUT: brightness, night light, ICC response."""

from pathlib import Path
import struct
import subprocess
from tempfile import TemporaryDirectory

from color_icc_flow import P3, matrix_profile
from color_sdr_flow import SRGB_D50, gamma_profile
from kms_hdr_flow import edid

PROPS = "formats XR24\nGAMMA_LUT 51 7\nGAMMA_LUT_SIZE 52 0 256\nACTIVE 56 1\n"
MATRIX_PROPS = PROPS + "CTM 53 9\nDEGAMMA_LUT 54 11\nDEGAMMA_LUT_SIZE 55 0 "
ENTRIES = 256


def plan(wm, root, config):
    (root / "config").write_text(config)

    return subprocess.check_output(
        [wm, "--backend", "kms", "--dry-run", "--config", root / "config", "--kms-snapshot", root],
        text=True,
    ).splitlines()


def table(lines):
    """Entries of the printed GAMMA_LUT line as {first, mid, last: (r, g, b)}."""
    row = next(line for line in lines if line.startswith("GAMMA_LUT id=51"))
    fields = dict(field.split("=") for field in row.split()[1:])
    assert fields["entries"] == str(ENTRIES), row

    return {key: tuple(map(int, fields[key].split(","))) for key in ("first", "mid", "last")}


def near(got, want, tolerance=64):
    assert all(abs(g - w) <= tolerance for g, w in zip(got, want)), (got, want)


def run(wm):
    with TemporaryDirectory() as tmp:
        root = Path(tmp)
        (root / "edid").write_bytes(edid(False))
        (root / "properties").write_text(PROPS)

        # Neutral tuning leaves the table alone; the restore line keeps the old value.
        lines = plan(wm, root, "")
        assert "GAMMA_LUT unused: software stage or neutral" in lines, lines
        assert "restore: GAMMA_LUT id=51 value=7" in lines, lines
        assert "DPMS dry-run: ACTIVE id=53 off=0 on=1 restore=1" in lines, lines

        # Brightness 50% scales light: the top entry is 0.5^(1/2.2) of full drive.
        top = round(65535 * 0.5 ** (1 / 2.2))
        lut = table(plan(wm, root, "output {\n brightness = 50\n}\n"))
        assert lut["first"] == (0, 0, 0), lut
        near(lut["last"], (top,) * 3)
        near(lut["mid"], (round(65535 * (128 / 255) * 0.5 ** (1 / 2.2)),) * 3, 600)

        # Night light keeps red at full drive and lowers blue most.
        red, green, blue = table(plan(wm, root, "output {\n night-temperature = 3400\n}\n"))["last"]
        assert red >= 65535 - 64 and blue < green < red, (red, green, blue)

        # A tone response profile shifts the middle toward a brighter code on a gamma 2.4 panel.
        path = root / "gamma24.icc"
        path.write_bytes(gamma_profile(2.4))
        mid = table(plan(wm, root, f"output {{\n icc = {path}\n}}\n"))["mid"]
        assert mid[0] > round(65535 * (128 / 255)) + 1000, mid

        # Display primaries mix channels: needs CTM, so the software stage keeps it.
        path = root / "p3.icc"
        path.write_bytes(matrix_profile(P3))
        lines = plan(wm, root, f"output {{\n icc = {path}\n}}\n")
        assert "GAMMA_LUT unused: software stage or neutral" in lines, lines

        (root / "properties").write_text(MATRIX_PROPS + "256\n")
        lines = plan(wm, root, f"output {{\n icc = {path}\n vividness = 50\n}}\n")
        matrix = next(line for line in lines if line.startswith("CTM id=53 bytes=72 words="))
        words = [int(word, 16) for word in matrix.split("words=")[1].split(",")]
        assert len(words) == 9 and 0 < words[1] < 2**32 and words[0] < 2**32, words
        assert "restore: CTM id=53 value=9" in lines, lines
        assert "restore: DEGAMMA_LUT id=54 value=11" in lines, lines

        blob = next(line for line in lines if line.startswith("DEGAMMA_LUT blob="))
        payload = bytes.fromhex(blob.split("=", 1)[1])
        assert len(payload) == ENTRIES * 8, len(payload)

        for index, rgb in enumerate(struct.iter_unpack("=4H", payload)):
            expected = round(65535 * (index / 255) ** 2.2)
            near(rgb, (expected,) * 3 + (0,), 1)

        assert table(lines)["mid"][0] > 46000
        full = plan(wm, root, f"output {{\n icc = {path}\n vividness = 100\n}}\n")
        identity = next(line for line in full if line.startswith("CTM id="))
        words = [int(word, 16) for word in identity.split("words=")[1].split(",")]
        assert words == [2**32 if i % 4 == 0 else 0 for i in range(9)], words

        (root / "properties").write_text(MATRIX_PROPS + "1\n")
        lines = plan(wm, root, f"output {{\n icc = {path}\n}}\n")
        assert not any(line.startswith(("CTM id=", "DEGAMMA_LUT id=")) for line in lines), lines

        # Without the property in the snapshot nothing is planned or restored.
        (root / "properties").write_text("formats XR24\n")
        lines = plan(wm, root, "output {\n brightness = 50\n}\n")
        assert not any("GAMMA_LUT" in line for line in lines), lines
        assert not any(line.startswith("DPMS dry-run:") for line in lines), lines
