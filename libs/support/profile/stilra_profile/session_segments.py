"""Read a capture's whole-session recording (`session-segments/`), one segment at a time.

Format: libs/support/trace/src/profile/recorder/session/segment.rs (read only here). A segment is
a zstd frame (raw when libzstd was missing) holding `SPS1`, the name table, then fixed 57-byte
records. Segments are named `seg-NNNNNNNN.seg`; the sequence number is the order of writing.
`pruned.json` / `session.recording.json` say what the disk cap already deleted.
"""

import json
from pathlib import Path
import shutil
import struct
import zipfile

try:
    from compression import zstd
except ImportError:  # Python before 3.14
    zstd = None

DIRECTORY = "session-segments"
MAGIC = b"SPS1"
ZSTD_MAGIC = b"\x28\xb5\x2f\xfd"
NO_DURATION = 2**64 - 1
# The dump keeps about this many samples (DECODE_BUDGET in recorder/session.rs) for analysis.
ANALYSIS_BUDGET = 1_300_000
RECORD = struct.Struct("<IQQQQQQIB")
HEAD = struct.Struct("<I")


def decode(data):
    """Return (names, record iterator) of one segment file, or None when truncated or foreign."""
    if data.startswith(ZSTD_MAGIC):
        if zstd is None:
            raise RuntimeError("zstd segments need Python 3.14 (compression.zstd)")

        try:
            data = zstd.decompress(data)
        except (zstd.ZstdError, ValueError):
            return None

    if data[:4] != MAGIC or len(data) < 12:
        return None

    view = memoryview(data)
    offset = 4

    try:
        (count,) = HEAD.unpack_from(view, offset)
        offset += 4
        names = []

        for _ in range(count):
            (length,) = struct.unpack_from("<H", view, offset)
            offset += 2
            names.append(bytes(view[offset : offset + length]).decode("utf-8", "replace"))
            offset += length

        (total,) = HEAD.unpack_from(view, offset)
        offset += 4
    except struct.error:
        return None

    body = view[offset : offset + total * RECORD.size]

    return names, RECORD.iter_unpack(body)


def event(name, row, pid):
    """The Chrome trace event `Snapshot::write_chrome` would have written for one record."""
    _, stamp, duration, a0, a1, a2, a3, thread, counter = row
    result = {"pid": pid, "tid": thread, "ts": stamp / 1000, "name": name}

    if duration != NO_DURATION:
        result.update(ph="X", dur=duration / 1000)
    elif counter:
        result["ph"] = "C"
    else:
        result.update(ph="i", s="t")

    if counter and name.startswith("memory:"):
        result["args"] = {"value": a0, "id": a1, "width": a2, "height": a3}
    elif counter:
        result["args"] = {"value": a0}
    else:
        result["args"] = {"arg0": a0, "arg1": a1, "arg2": a2, "arg3": a3}

    return result


def read_json(path):
    try:
        return json.loads(path.read_text())
    except (OSError, ValueError):
        return None


class Recording:
    """Segments of one capture directory, ordered, with the prune marker."""

    def __init__(self, directory):
        self.root = Path(directory) / DIRECTORY
        index = read_json(self.root / "index.json") or []
        listed = {row["file"]: row for row in index if isinstance(row, dict) and "file" in row}
        files = sorted(self.root.glob("seg-*.seg")) if self.root.is_dir() else []
        self.rows = [
            {"path": path, **listed.get(path.name, {})} for path in files if path.is_file()
        ]
        status = read_json(Path(directory) / "session.recording.json") or {}
        self.pruned = (
            status
            if status.get("pruned_segments")
            else read_json(self.root / "pruned.json") or status
        )
        self.read = 0
        self.covered = 0
        self.analysed = 0
        self.skipped = 0
        self.totals = {}

    def __bool__(self):
        return bool(self.rows)

    @property
    def first_ns(self):
        """Oldest sample time, from the index."""
        return min((row["first_ns"] for row in self.rows if row.get("first_ns")), default=None)

    @property
    def last_ns(self):
        return max((row.get("last_ns", 0) for row in self.rows), default=None) or None

    def open(self, row):
        try:
            decoded = decode(row["path"].read_bytes())
        except OSError:
            decoded = None

        if decoded is None:
            self.skipped += 1
        else:
            self.read += 1

        return decoded

    def count(self, name, busy_ns):
        stat = self.totals.setdefault(name, [0, 0])
        stat[0] += 1
        stat[1] += busy_ns

    def count_trace(self, events):
        """Add the dump's own compositor events so `totals` covers the whole span."""
        for item in events:
            if item.get("ph") != "M" and "name" in item:
                self.count(item["name"], round(item.get("dur", 0) * 1000))

    def analysed_from(self, before_ns):
        """Index of the oldest segment whose events the analyzers also keep in memory.

        Walks from the newest segment until `ANALYSIS_BUDGET` samples are covered, so the
        analyzers' event lists stay about twice the dump's own while trace.json gets everything.
        """
        total = 0
        index = len(self.rows)

        for position in range(len(self.rows) - 1, -1, -1):
            row = self.rows[position]

            if row.get("first_ns") and row["first_ns"] >= before_ns:
                index = position
                continue

            total += row.get("samples") or 0

            if total > ANALYSIS_BUDGET:
                break

            index = position

        return index

    def events(self, pid, before_ns):
        """Chrome events older than `before_ns`, in segment order; one decoded segment in memory.

        Every segment is read and counted (`totals`); only the newest `ANALYSIS_BUDGET` samples
        are yielded, so trace.json and the analyzers stay bounded however long the session ran.
        """
        keep = self.analysed_from(before_ns)

        for position, row in enumerate(self.rows):
            if row.get("first_ns") and row["first_ns"] >= before_ns:
                self.covered += 1
                continue

            if (decoded := self.open(row)) is None:
                continue

            names, records = decoded
            older = [record for record in records if record[1] < before_ns]

            for record in older:
                name = names[record[0]] if record[0] < len(names) else "?"
                self.count(name, 0 if record[2] == NO_DURATION else record[2])

            if position < keep:
                continue

            self.analysed += 1
            older.sort(key=lambda record: record[1])

            for record in older:
                yield event(names[record[0]] if record[0] < len(names) else "?", record, pid)

    def summary(self, frames_from_ns=None, end_ns=0):
        """What the report says about the span; `end_ns` is when the dump was taken."""
        mib = 2**20
        pruned = self.pruned or {}
        first, last = self.first_ns, max(self.last_ns or 0, end_ns) or None
        result = {
            "segments": len(self.rows),
            "segments_read": self.read,
            "segments_in_trace": self.covered,
            "segments_unreadable": self.skipped,
            "first_ns": first,
            "last_ns": last,
            "span_s": (last - first) / 1e9 if first and last and last >= first else 0,
            "pruned_segments": pruned.get("pruned_segments", 0),
            "pruned_bytes": pruned.get("pruned_bytes", 0),
            "pruned_before_ns": pruned.get("pruned_before_ns", 0),
            "frames_from_ns": frames_from_ns,
        }
        line = (
            f"Session span {result['span_s']:.1f} s "
            f"(monotonic {first} to {last} ns) · {self.read} of {len(self.rows)} segments read"
            f"{f', {self.covered} already in the compositor trace' if self.covered else ''}"
        )

        if self.skipped:
            line += f" ({self.skipped} unreadable)"

        if result["pruned_segments"]:
            line += (
                f" · PRUNED {result['pruned_segments']} oldest segments "
                f"({result['pruned_bytes'] / mib:.1f} MiB): nothing before monotonic "
                f"{result['pruned_before_ns']} ns is recorded"
            )
        else:
            line += " · nothing pruned"

        if self.read > self.analysed:
            line += (
                f" · every segment is counted below, but trace.json and the event sections "
                f"(cadence, commits, input) keep the newest {self.analysed + self.covered}"
            )

        if frames_from_ns and first and frames_from_ns > first:
            line += f" · frame sections cover only the newest {(last - frames_from_ns) / 1e9:.1f} s"

        span_s = result["span_s"] or 1
        busiest = sorted(self.totals.items(), key=lambda item: (-item[1][1], -item[1][0]))[:8]
        result["events"] = [
            {
                "name": name,
                "count": count,
                "per_s": count / span_s,
                "busy_ms": busy / 1e6,
                "busy_percent": 100 * busy / 1e9 / span_s,
            }
            for name, (count, busy) in busiest
        ]
        result["line"] = line
        result["lines"] = [
            f"  - {row['name']}: {row['count']} events ({row['per_s']:.1f}/s), "
            f"{row['busy_ms']:.1f} ms busy ({row['busy_percent']:.2f}% of the span)"
            for row in result["events"]
        ]

        return result


def unpack(archive):
    """Extract a profile zip beside itself (segments are stored); return the capture directory."""
    archive = Path(archive)
    target = archive.with_suffix("")

    with zipfile.ZipFile(archive) as bundle:
        names = [name for name in bundle.namelist() if name.endswith("/capture.json")]

        if not names:
            raise ValueError(f"{archive} holds no capture.json")

        shutil.rmtree(target, ignore_errors=True)
        target.mkdir(mode=0o700)

        for info in bundle.infolist():
            bundle.extract(info, target)

    return target / Path(min(names, key=len)).parent
