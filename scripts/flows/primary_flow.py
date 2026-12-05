"""Primary selection: zwp_primary_selection, independence from the clipboard, data-control."""

import subprocess as sp
from flow_session import HELPER, line, session


def paste_primary(s, expected):
    """A fresh focused client sees the primary selection and pastes it."""
    dest = s.process([HELPER, "50", "paste-primary"], stderr=sp.PIPE)
    line(dest.stderr, b"primary")
    s.send("Escape")
    line(dest.stderr, b"pasted primary " + expected)


def primary_select():
    with session() as s:
        # One focused client selects; another, focused later, reads it.
        owner = s.client(95)
        s.send("p")
        line(owner.stderr, b"primary")
        listener = s.process([HELPER, "control-ext", "listen"], stderr=sp.PIPE)
        line(listener.stderr, b"control primary text/plain primary text")
        paste_primary(s, b"primary text")

        owner.kill()
        owner.wait()
        line(listener.stderr, b"control primary none")
        s.finish()


def primary_independent():
    with session() as s:
        owner = s.client(95)
        s.send("c")
        line(owner.stderr, b"selection")
        s.send("p")
        line(owner.stderr, b"primary")

        # Primary does not replace the clipboard.
        dest = s.process([HELPER, "50", "paste"], stderr=sp.PIPE)
        line(dest.stderr, b"selection")
        s.send("Escape")
        line(dest.stderr, b"pasted selected text")

        # The clipboard does not replace primary, which also survives the focus changes.
        paste_primary(s, b"primary text")
        s.finish()


def lines_until(stream, pattern):
    """Lines read up to and including the first match."""
    seen = []

    while True:
        seen.append(line(stream, b"control"))

        if pattern in seen[-1]:
            return seen


def control_flow(mode):
    with session() as s:
        owner = s.client(95)
        listener = s.process([HELPER, mode, "listen"], stderr=sp.PIPE)
        line(listener.stderr, b"control ready")

        # A primary change reaches the listener without focus.
        s.send("p")
        line(listener.stderr, b"control primary text/plain primary text")

        # A clipboard change produces no primary event.
        s.send("c")
        seen = lines_until(listener.stderr, b"control selection text/plain selected text")
        assert not any(b"control primary" in text for text in seen), seen

        # The listener sets primary; a regular client pastes it.
        setter = s.process([HELPER, mode, "set-primary", "from_control"], stderr=sp.PIPE)
        line(setter.stderr, b"control set-primary")
        line(listener.stderr, b"control primary text/plain from_control")
        paste_primary(s, b"from_control")

        # Clearing reaches the listener.
        clear = s.process([HELPER, mode, "clear-primary"], stderr=sp.PIPE)
        line(clear.stderr, b"control cleared-primary")
        line(listener.stderr, b"control primary none")
        line(setter.stderr, b"control cancelled")
        s.finish()


def primary_control_ext():
    control_flow("control-ext")


def primary_control_wlr():
    control_flow("control-wlr")


PRIMARY_FLOWS = (primary_select, primary_independent, primary_control_ext, primary_control_wlr)
