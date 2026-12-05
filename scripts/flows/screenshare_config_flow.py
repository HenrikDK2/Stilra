"""Screen sharing configuration flows: the screenshare block and its exclude rules."""

import os
import re
import subprocess as sp
import tempfile
from pathlib import Path
from flow_session import BIN, line
from share_portal import fields, portal_session


SCREENSHARE_CONFIG = """screenshare {
    max-fps = auto
    future-setting = anything
    exclude password-managers { }
    exclude notifications {
        mode = mask
    }
    exclude {
        app-id = org.keepassxc.*
        mode   = blur
    }
    exclude {
        title = *Private Browsing*
    }
    exclude {
        layer = launcher
    }
}
"""

SETTINGS = """screenshare {{
    direct             = deny
    max-fps            = {fps}
    resize             = {resize}
    stream-size        = {size}
    border             = {border}
    hide-notifications = {hide}
    remember           = {remember}
    keepalive          = {keepalive}
}}
"""

NON_DEFAULT = SETTINGS.format(
    fps=60,
    resize="resize",
    size="half",
    border="no",
    hide="no",
    remember="never",
    keepalive="2s",
)

DEFAULTS = SETTINGS.format(
    fps="auto",
    resize="fit",
    size="auto",
    border="yes",
    hide="yes",
    remember="ask",
    keepalive="off",
)

SETTING_ERRORS = """screenshare {
    max-fps = 10
    resize = stretch
    stream-size = 4k
    border = maybe
    hide-notifications = 1
    remember = sometimes
    keepalive = soon
}
"""

SCREENSHARE_ERRORS = """exclude {
    app-id = x
}
screenshare {
    exclude {
        app-id = a
        title = b
    }
    exclude {
        title = *Private*Browsing*
        mode = blur
    }
    exclude vaults { }
    exclude notifications {
        layer = x
    }
    exclude {
        mode = frost
    }
}
"""


def screenshare_config():
    with tempfile.TemporaryDirectory(prefix="wm-screenshare-") as directory:
        config = Path(directory) / "stilra/config"
        config.parent.mkdir()
        check = [BIN / "wm", "--check-config", config]
        env = dict(os.environ, XDG_RUNTIME_DIR=directory)
        config.write_text(SCREENSHARE_CONFIG)
        valid = sp.run(check, env=env, capture_output=True, text=True)
        assert valid.returncode == 0, valid.stderr
        config.write_text(SCREENSHARE_ERRORS)
        errors = sp.run(check, env=env, capture_output=True, text=True)
        assert errors.returncode == 1

        for location, reason in [
            ("1:1", "inside screenshare"),
            ("7:17", "only one match key"),
            ("10:17", "wildcards only at the ends"),
            ("11:16", "only with app-id"),
            ("13:13", "not an exclude preset"),
            ("15:17", "preset already chooses"),
            ("17:5", "needs one match key"),
            ("18:16", "Choose mask or blur"),
        ]:
            assert re.search(rf":{location}: .*{reason}", errors.stderr), errors.stderr

        config.write_text(SETTING_ERRORS)
        errors = sp.run(check, env=env, capture_output=True, text=True)
        assert errors.returncode == 1

        for location, reason in [
            ("2:15", "Enter auto or a frame rate"),
            ("3:14", "'stretch' is not a choice"),
            ("4:19", "'4k' is not a choice"),
            ("5:14", "'maybe' is not a choice"),
            ("6:26", "'1' is not a choice"),
            ("7:16", "'sometimes' is not a choice"),
            ("8:17", "Enter off or a duration"),
        ]:
            assert re.search(rf":{location}: .*{reason}", errors.stderr), errors.stderr


def screenshare_settings():
    """Every setting reaches the portal at bind and on reload, and shapes streams and policy."""
    with portal_session(config=NON_DEFAULT) as (s, portal):
        bound = fields(portal.bound.split())
        # max_fps, stream_size half, size_mode resize, remember never, keepalive_ms, hide, border.
        assert bound["config"] == "60,2,1,1,2000,0,0", bound

        portal.ok("source out output WM-1")
        offer = portal.negotiate("session main out 1 0 0 0")
        assert offer["stream"] == "160x120" and offer["max"] == "160x120", offer
        assert offer["policy"] == "0,2000", offer

        config = s.path / "config/stilra/config"
        config.write_text(DEFAULTS)
        line(s.wm.stderr, b"^config ok$")
        assert "config" in portal.poll()

        offer = portal.negotiate("session full out 1 0 0 0")
        assert offer["stream"] == "320x240", offer
        assert offer["policy"] == "0,0", offer
        s.finish()


DMABUF_APPS = """app org.example.* {
    share-dmabuf = yes
}
app org.example.Off {
    share-dmabuf = no
}
"""


def screenshare_dmabuf():
    """share-dmabuf apps get a LINEAR modifier offer and udmabuf slots over the same pages."""
    # Machines without an accessible /dev/udmabuf stay MemFd-only.
    usable = os.access("/dev/udmabuf", os.R_OK | os.W_OK)

    with portal_session(config=DMABUF_APPS) as (s, portal):
        clean = s.pixels() if usable else None
        bound = fields(portal.bound.split())
        assert bound["memory"] == ("3" if usable else "1"), bound
        portal.ok("source out output WM-1")

        off = portal.negotiate("session off out 1 0 0 0 org.example.Off")
        assert off["policy"] == "0,0" and off["modifiers"] == "", off

        offer = portal.negotiate("session cam out 1 0 0 0 org.example.Cam")
        assert offer["policy"] == "1,0", offer
        assert offer["modifiers"] == ("XR24:0x0" if usable else ""), offer

        if not usable:
            s.finish()
            return

        width, height = offer["max"].split("x")
        pool = portal.cmd(f"pool cam 2 {offer['serial']} {width} {height} 3").split()
        assert pool[:3] == ["pool", "cam", "320x240"], pool
        assert fields(pool)["fds"] == "2" and fields(pool)["dmabufs"] == "2", pool
        assert fields(pool)["exporter"] == "udmabuf", pool

        portal.ok("arm cam 0")
        frame, pixels = portal.frame("cam")
        assert frame["crop"] == "0,0,320,240", frame
        assert pixels == clean
        s.finish()
