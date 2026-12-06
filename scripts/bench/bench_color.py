"""Matched color-management workloads for both Stage 2 output renderers."""

import os
from pathlib import Path

from desktop_commit import commit_frames
from icc_fixture import P3, lut_profile


def icc(count, hdr=False):
    config = Path(os.environ["WM_BENCH_CONFIG"])
    profile = config.with_suffix(".icc")
    profile.write_bytes(lut_profile(P3, interaction=0.15))
    config.write_text(f"output {{\n icc = {profile}\n}}\n")
    latency, cpu = commit_frames(count, hdr=hdr, pq=hdr, measure_cpu=True)
    label = "HDR ICC" if hdr else "ICC"

    return {f"{label} commit/frame": latency, f"{label} CPU/frame": [cpu]}


def hdr_icc(count):
    return icc(count, hdr=True)


def night_light(count):
    config = Path(os.environ["WM_BENCH_CONFIG"])
    config.write_text("output {\n night-temperature = 4500\n}\n")
    latency, cpu = commit_frames(count, measure_cpu=True)

    return {"Night light commit/frame": latency, "Night light CPU/frame": [cpu]}


def uncorrected_color(count):
    latency, cpu = commit_frames(count, measure_cpu=True)

    return {"Uncorrected commit/frame": latency, "Uncorrected CPU/frame": [cpu]}


COLOR_WORKLOADS = (icc, hdr_icc, night_light, uncorrected_color)
