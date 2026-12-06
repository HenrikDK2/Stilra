"""Read the compositor's AMD DRM device state during profile capture."""

import json
from pathlib import Path
import time

from .proc import PROC, entries, number, read

INTERVAL_NS = 100_000_000


def devices(pid):
    nodes = set()

    for fd in entries(PROC / str(pid) / "fd"):
        try:
            target = fd.readlink()
        except OSError:
            continue

        if target.parent == Path("/dev/dri"):
            nodes.add(target.name)

    result = set()

    for node in nodes:
        path = (Path("/sys/class/drm") / node / "device").resolve()

        if (path / "gpu_busy_percent").is_file() and (path / "driver").resolve().name == "amdgpu":
            result.add(path)

    return sorted(result)


def clock(path):
    for line in read(path).splitlines():
        if line.endswith("*"):
            words = line.split()
            level = number(words[0].rstrip(":"))
            mhz = number(words[1].lower().removesuffix("mhz")) if len(words) > 1 else None
            return level, mhz

    return None, None


class GpuState:
    def __init__(self, pid):
        self.targets = [
            (path, next((path / "hwmon").glob("hwmon*/temp1_input"), None)) for path in devices(pid)
        ]

    def sample(self):
        for path, temperature in self.targets:
            core_level, core_mhz = clock(path / "pp_dpm_sclk")
            memory_level, memory_mhz = clock(path / "pp_dpm_mclk")
            yield {
                "device": path.name,
                "mono_ns": time.monotonic_ns(),
                "busy_percent": number(read(path / "gpu_busy_percent")),
                "core_mhz": core_mhz,
                "core_level": core_level,
                "memory_mhz": memory_mhz,
                "memory_level": memory_level,
                "power_mode": read(path / "power_dpm_force_performance_level").strip() or None,
                "temperature_mc": number(read(temperature)) if temperature else None,
            }

    def write(self, stream):
        for snapshot in self.sample():
            stream.write(json.dumps(snapshot, separators=(",", ":")) + "\n")
