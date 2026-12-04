"""Screen sharing configuration flows: the screenshare block and its exclude rules."""

import os
import re
import subprocess as sp
import tempfile
from pathlib import Path
from flow_session import BIN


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
        config = Path(directory) / "wm/config"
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
