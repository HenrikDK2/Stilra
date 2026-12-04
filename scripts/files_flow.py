"""Flows for the wm side of the `files` file manager contract."""

from flow_session import HELPER, line, session
from layout_flow import FOCUS

# The design's full `files` block: nested blocks, quoted values, comments and
# key = value lines that would be errors anywhere else in the wm config.
FILES_BLOCK = """files {
    theme           = inherit    # inherit | light | dark
    view            = list
    sort            = modified desc
    thumbnail-max   = 64MB
    terminal        = "foot --title \\"Files # here\\""
    archiver        = bsdtar
    compress-level {
        zip = 6
        xz  = 6
    }
    devices {
        hide           = /boot /efi
        show-unmounted = yes
        nested { }
    }
    keys {
        Ctrl+Alt+T = terminal
        Ctrl+D     = none
    }
}
"""


def files_config():
    # A setting after the block proves parsing resumes at the top level.
    config = FILES_BLOCK + f"terminal = {HELPER} 95\n"

    with session(config="") as s:
        (s.path / "config/wm/config").write_text(config)
        line(s.wm.stderr, b"^config ok$")
        s.send("Super+Return")
        line(s.wm.stderr, b"entered")
        s.pixels((0, 0, FOCUS), (16, 16, 95))
        trace = s.finish()
        assert ["config", "error"] not in trace
