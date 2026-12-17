#!/usr/bin/env python3
"""Run the WM pixel comparison twice under the CI Vulkan environment."""

import argparse
import json
import os
import re
import struct
import subprocess
import sys
import zlib
from pathlib import Path

TEST = "render::gpu::propagation::tests::pixels::propagated_cached_pixels_match_complete_refiltering"
COMMAND = [
    "cargo",
    "test",
    "--locked",
    "--profile",
    "flow",
    "-p",
    "stilra-wm",
    "--lib",
    TEST,
    "--",
    "--exact",
    "--nocapture",
    "--test-threads=1",
]
CASES = {
    "window-capsule",
    "window-wallpaper",
    "window-clipped",
    "window-live",
    "window-gap",
    "window-live-update",
    "reference-overlap",
    "reference-move",
    "blur-full",
    "blur-limited",
    "blur-small",
    "hidden-reveal",
    "hidden-composed",
    "hidden-multiple",
    "removal",
    "reorder",
    "replacement",
    "alpha",
    "region-shape",
    "outline",
    "shift",
    "incoming",
    "blurred-shift",
    "scaled-shift",
    "translucent-outline",
    "inactive-outline",
}


def run(folder):
    folder.mkdir()
    log = folder.with_suffix(".log")
    with (
        log.open("x", encoding="utf-8") as output,
        subprocess.Popen(
            COMMAND,
            env=dict(os.environ, STILRA_PIXEL_DIR=str(folder)),
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
            errors="replace",
        ) as process,
    ):
        for line in process.stdout:
            output.write(line)
            output.flush()
            print(line, end="", flush=True)
    if process.returncode:
        raise ValueError(f"Cargo exited with {process.returncode}")
    text = log.read_text(encoding="utf-8")
    if re.search(r"\bskip(?:ped|ping)?\b", text, re.IGNORECASE):
        raise ValueError("skipped test or Vulkan path")
    # With --nocapture, renderer diagnostics can split libtest's status line.
    status = re.sub(r"WM pixel renderer: [^\n]+\n", "", text)
    if status.splitlines().count(f"test {TEST} ... ok") != 1:
        raise ValueError("missing or duplicate passing pixel test")
    results = [line for line in text.splitlines() if line.startswith("test result:")]
    if len(results) != 1 or not results[0].startswith(
        "test result: ok. 1 passed; 0 failed; 0 ignored;"
    ):
        raise ValueError("expected one successful test result")


def read_file(path):
    if path.is_symlink() or not path.is_file():
        raise ValueError(f"missing regular file {path.name}")
    return path.read_bytes()


def png(path, width, height):
    # stilra-image emits 8-bit RGB or RGBA with a single IDAT chunk.
    data = read_file(path)
    if not data.startswith(b"\x89PNG\r\n\x1a\n"):
        raise ValueError(f"invalid PNG signature in {path.name}")
    offset = 8
    chunks = {}
    for kind in (b"IHDR", b"IDAT", b"IEND"):
        size = int.from_bytes(data[offset : offset + 4], "big")
        start = offset + 4
        end = start + 4 + size
        offset = end + 4
        if (
            offset > len(data)
            or data[start : start + 4] != kind
            or zlib.crc32(data[start:end]) != int.from_bytes(data[end:offset], "big")
        ):
            raise ValueError(f"invalid {kind.decode()} in {path.name}")
        chunks[kind] = data[start + 4 : end]
    if offset != len(data) or chunks[b"IEND"]:
        raise ValueError(f"invalid PNG end in {path.name}")
    header = chunks[b"IHDR"]
    if header not in (
        struct.pack(">IIBB3x", width, height, 8, color) for color in (2, 6)
    ):
        raise ValueError(f"unexpected dimensions or format in {path.name}")
    channels = 3 if header[9] == 2 else 4
    stride = 1 + width * channels
    rows = zlib.decompress(chunks[b"IDAT"])
    if len(rows) != stride * height or max(rows[::stride]) > 4:
        raise ValueError(f"invalid PNG scanlines in {path.name}")
    # All filters encode black RGB against black neighbors as zero.
    if path.name == "diff.png" and (
        channels != 3
        or any(any(rows[i + 1 : i + stride]) for i in range(0, len(rows), stride))
    ):
        raise ValueError("diff.png is not black")
    return data


def evidence(folder):
    if folder.is_symlink() or not folder.is_dir():
        raise ValueError("missing case directory")
    name = folder.name
    width, height = (101, 73) if name.startswith("reference-") else (96, 96)
    report = read_file(folder / "report.json")
    fields = json.loads(report)
    if not isinstance(fields, dict) or fields.get("case") != name:
        raise ValueError("invalid case in report.json")
    for key, expected in (("width", width), ("height", height), ("changed_pixels", 0)):
        if type(fields.get(key)) is not int or fields[key] != expected:
            raise ValueError(f"expected {key}={expected}, received {fields.get(key)!r}")
    if fields.get("first_mismatch") is not None:
        raise ValueError("report includes a mismatch")
    expected = png(folder / "expected.png", width, height)
    if png(folder / "actual.png", width, height) != expected:
        raise ValueError("expected.png and actual.png differ")
    return report, expected, png(folder / "diff.png", width, height)


def verify(output):
    output.mkdir(parents=True, exist_ok=True)
    if any(output.iterdir()):
        raise ValueError(f"output directory must be empty: {output}")
    if (
        not os.environ.get("VK_DRIVER_FILES")
        or os.getenv("VK_LOADER_LAYERS_DISABLE") != "*"
    ):
        raise ValueError("set VK_DRIVER_FILES and VK_LOADER_LAYERS_DISABLE='*'")
    failures = []
    runs = []
    for index in (1, 2):
        folder = output / f"run-{index}"
        cases = {}
        runs.append(cases)
        try:
            run(folder)
        except (OSError, ValueError) as error:
            failures.append(f"{folder.name}: {error}")
            # A failed run leaves no trustworthy case folders; per-case
            # "missing case directory" lines would only bury the real cause.
            continue
        extras = {path.name for path in folder.iterdir()} - CASES
        if extras:
            failures.append(f"{folder.name}: unexpected entries {sorted(extras)}")
        for name in sorted(CASES):
            try:
                cases[name] = evidence(folder / name)
            except (OSError, ValueError, zlib.error) as error:
                failures.append(f"{folder.name}/{name}: {error}")
    first, second = runs
    common = first.keys() & second.keys()
    unstable = sorted(name for name in common if first[name] != second[name])
    for name in unstable:
        failures.append(f"{name}: images or report changed between runs")
    status = "FAIL" if failures else "PASS"
    summary = (
        f"WM pixel checks **{status}** — valid comparisons "
        f"{len(first)}/{len(CASES)} and {len(second)}/{len(CASES)}, "
        f"identical evidence {len(common) - len(unstable)}/{len(CASES)}."
    )
    for failure in failures:
        print(failure, file=sys.stderr)
    return summary, bool(failures)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        summary, failed = verify(args.output.resolve())
    except (OSError, ValueError) as error:
        print(error, file=sys.stderr)
        summary = "WM pixel checks **FAIL** — verification incomplete."
        failed = True
    print(summary)
    if path := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(path, "a", encoding="utf-8") as output:
            print(summary, file=output)
    return int(failed)


if __name__ == "__main__":
    sys.exit(main())
