"""Resource counters for measured compositor windows."""

from pathlib import Path

from bench_stats import counters, fields
import bench_session as bench


def gpu_time(pid):
    """Total DRM engine ns, counting each client/engine pair once."""
    engines = {}

    for path in Path(f"/proc/{pid}/fdinfo").iterdir():
        try:
            data = dict(line.split(":", 1) for line in path.read_text().splitlines() if ":" in line)
        except (FileNotFoundError, PermissionError):
            continue

        if "drm-client-id" not in data:
            continue

        for key, value in data.items():
            if key.startswith("drm-engine-") and value.endswith(" ns"):
                identity = (data.get("drm-pdev"), data["drm-client-id"], key)
                engines[identity] = int(value.split()[0])

    return engines


class ResourceWindow:
    """Measure compositor counters at the workload boundary, outside latency samples."""

    def observe(self, pid, edge):
        cpu = counters(pid)
        gpu = gpu_time(pid)

        if edge == "start":
            self.before = cpu
            self.gpu_before = gpu
            return

        memory = fields(Path(f"/proc/{pid}/smaps_rollup"))
        gpu_ns = None

        if gpu and gpu.keys() == self.gpu_before.keys():
            delta = [gpu[key] - self.gpu_before[key] for key in gpu]

            if min(delta) >= 0:
                gpu_ns = sum(delta)

        self.metrics = {
            "cpu_ns": cpu.cpu_ns - self.before.cpu_ns,
            "rss_kib": memory["Rss"],
            "pss_kib": memory["Pss"],
            "wakeups": cpu.voluntary_switches - self.before.voluntary_switches,
            "gpu_ns": gpu_ns,
        }

    def workload(self, scenario, count):
        token = bench.resource_observer.set(self.observe)

        try:
            return scenario(count)
        finally:
            bench.resource_observer.reset(token)
