"""Resource counters for measured compositor windows."""

from pathlib import Path

from bench_stats import CLOCK, counters, fields
import bench_session as bench

POWERCAP = Path("/sys/devices/virtual/powercap")


def rapl_packages():
    packages = {}

    for zone in POWERCAP.glob("*/intel-rapl:*"):
        try:
            if (zone / "name").read_text().startswith("package-"):
                packages[zone] = (
                    int((zone / "energy_uj").read_text()),
                    int((zone / "max_energy_range_uj").read_text()),
                )
        except OSError:
            continue

    return packages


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

    def __init__(self, *, rapl=False):
        self.rapl = rapl
        self.companions = {}

    def observe(self, pid, edge, companion=None):
        if companion is not None:
            if edge == "start":
                self.companions[companion] = ResourceWindow()

            self.companions[companion].sample(pid, edge, companion=True)
            return

        self.sample(pid, edge, companion=False)

    def sample(self, pid, edge, *, companion):
        cpu = counters(pid)
        now = CLOCK()
        gpu = {} if companion else gpu_time(pid)

        if edge == "start":
            self.before = cpu
            self.started = now
            self.gpu_before = gpu
            self.package_before = rapl_packages() if self.rapl else {}
            return

        packages = rapl_packages() if self.package_before else {}

        try:
            memory = fields(Path(f"/proc/{pid}/smaps_rollup"))
        except PermissionError:
            if not companion:
                raise

            # Authentication agents disable process dumps, including smaps access.
            memory = {"Rss": fields(Path(f"/proc/{pid}/status"))["VmRSS"], "Pss": None}

        gpu_ns = None

        if gpu and gpu.keys() == self.gpu_before.keys():
            delta = [gpu[key] - self.gpu_before[key] for key in gpu]

            if min(delta) >= 0:
                gpu_ns = sum(delta)

        cpu_ns = cpu.cpu_ns - self.before.cpu_ns
        wakeups = cpu.voluntary_switches - self.before.voluntary_switches
        duration_ns = now - self.started
        self.metrics = {
            "cpu_ns": cpu_ns,
            "rss_kib": memory["Rss"],
            "pss_kib": memory["Pss"],
            "wakeups": wakeups,
            "gpu_ns": gpu_ns,
            "duration_ns": duration_ns,
            "cpu_ms_per_s": cpu_ns * 1_000 / duration_ns,
            "wakeups_per_s": wakeups * 1_000_000_000 / duration_ns,
        }

        if self.rapl:
            self.metrics["package_energy_uj"] = (
                sum(
                    (value - self.package_before[zone][0]) % period
                    for zone, (value, period) in packages.items()
                )
                if packages and packages.keys() == self.package_before.keys()
                else None
            )

    def workload(self, scenario, count):
        token = bench.resource_observer.set(self.observe)

        try:
            return scenario(count)
        finally:
            bench.resource_observer.reset(token)

    def rows(self, results):
        for operation, samples in results.items():
            yield operation, samples, self.metrics

        for name, window in self.companions.items():
            yield f"Idle {name}", [], window.metrics
