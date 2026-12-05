"""Data-control (ext, wlr): an unfocused client reads and sets the selection."""

import subprocess as sp
from flow_session import HELPER, line, session


def control_flow(mode):
    with session() as s:
        # A regular focused client owns the selection first.
        owner = s.client(95)
        s.send("c")
        line(owner.stderr, b"selection")

        # A data-control client sees it on bind, without focus.
        listener = s.process([HELPER, mode, "listen"], stderr=sp.PIPE)
        line(listener.stderr, b"control selection text/plain selected text")
        line(listener.stderr, b"control ready")

        # It takes over: the listener sees the new selection, a regular client pastes it.
        setter = s.process([HELPER, mode, "set", "from_control"], stderr=sp.PIPE)
        line(setter.stderr, b"control set")
        line(listener.stderr, b"control selection text/plain from_control")
        dest = s.process([HELPER, "50", "paste"], stderr=sp.PIPE)
        line(dest.stderr, b"selection")
        s.send("Escape")
        line(dest.stderr, b"pasted from_control")

        # A second owner cancels the first.
        second = s.process([HELPER, mode, "set", "again"], stderr=sp.PIPE)
        line(second.stderr, b"control set")
        line(setter.stderr, b"control cancelled")
        line(listener.stderr, b"control selection text/plain again")

        # Clearing reaches the listener.
        clear = s.process([HELPER, mode, "clear"], stderr=sp.PIPE)
        line(clear.stderr, b"control cleared")
        line(listener.stderr, b"control selection none")
        s.finish()


def data_control_ext():
    control_flow("control-ext")


def data_control_wlr():
    control_flow("control-wlr")
