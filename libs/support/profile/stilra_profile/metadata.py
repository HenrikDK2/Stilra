"""Use the existing session diagnostics to identify the recording's builds."""

import hashlib
import json
import os
from pathlib import Path
import re

FIELD = re.compile(r'(\w+)=(?:Some\(("(?:\\.|[^"\\])*")\)|("(?:\\.|[^"\\])*")|(\S+))')


def build_metadata(pids, env=None):
    env = os.environ if env is None else env
    log_dir = env.get("STILRA_LOG_DIR")
    state = env.get("XDG_STATE_HOME")
    directory = (
        Path(log_dir)
        if log_dir
        else (Path(state) if state else Path.home() / ".local/state") / "stilra/logs"
    )
    builds = {}
    wm = {}

    for path in sorted(directory.glob("*.log*"), key=lambda path: path.name, reverse=True):
        if not re.fullmatch(r".+\.log(?:\.[12])?", path.name):
            continue

        try:
            with path.open(errors="replace") as stream:
                inspect(stream, pids, builds, wm)
        except OSError:
            continue

    return {"builds": list(builds.values()), **wm}


def inspect(stream, pids, builds, wm):
    for row in stream:
        prefix, _, message = row.partition(" msg=")
        header = prefix.split(maxsplit=6)

        if len(header) < 6 or not header[2].startswith("pid="):
            continue

        pid = header[2][4:]
        component = header[4].removeprefix("component=")
        category = header[5].removeprefix("category=")

        if pid not in pids or (category, component) not in (
            ("startup", component),
            ("config", "wm"),
            ("renderer", "wm"),
        ):
            continue

        fields = {}

        for key, wrapped, quoted, plain in FIELD.findall(prefix):
            if wrapped or quoted:
                try:
                    fields[key] = json.loads(wrapped or quoted)
                except ValueError:
                    continue
            else:
                fields[key] = plain

        if category == "startup" and message.strip() == "starting":
            build = {
                "pid": int(pid),
                "component": component,
                "version": fields.get("version"),
                "git_rev": fields.get("commit"),
            }
            builds[pid] = build

            if component == "wm":
                wm.update(version=build["version"], git_rev=build["git_rev"])
        elif category == "renderer" and "renderer" in fields:
            wm.update(renderer=fields["renderer"], gpu=fields.get("device"))
        elif category == "config" and message.strip() == "compositor configuration source":
            if (config := fields.get("path")) and config != "None":
                wm["config"] = config

                try:
                    wm["config_sha256"] = hashlib.sha256(Path(config).read_bytes()).hexdigest()
                except OSError:
                    pass
