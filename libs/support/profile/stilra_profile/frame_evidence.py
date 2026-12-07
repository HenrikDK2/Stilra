"""Adapt collector coverage and events for frame evidence."""

from .attribution import INPUT_KINDS, write_evidence
from .evidence import unavailable


def collect_frame_evidence(directory, events, capture, _session, coverage, frames):
    source = coverage["frames"]
    presentation = (
        source
        if any(frame.get("presented_ns") is not None for frame in frames)
        else unavailable("presentation feedback unavailable")
    )
    write_evidence(
        directory,
        events,
        frames,
        capture,
        coverage={"input": source, "commits": source, "presentation": presentation},
    )


FRAME_ANALYZER = (
    (
        *INPUT_KINDS,
        "key-delivery-surface",
        "pointer-delivery-surface",
        "client-commit",
        "buffer-ready",
        "surface-applied",
        "surface-queued",
        "surface-superseded",
        "surface-xwayland",
    ),
    collect_frame_evidence,
)
