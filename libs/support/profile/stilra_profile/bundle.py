"""Bundle one finished capture into a single private zip in $HOME for upload."""

import json
import os
from pathlib import Path
import re
import shutil
import socket
import subprocess
import sys
import time
import zipfile

WARN_BYTES = 200 * 1024 * 1024
KEEP = 5
PAD_SECONDS = 60
PREFIX = "stilra-profile-"
SUFFIX = ".zip"
LOG_NAME = re.compile(r".+\.log(?:\.[12])?")
WALL = re.compile(r"wall=(\d+(?:\.\d+)?)")
SYSTEM_COMMANDS = {
    "kernel": ["uname", "-a"],
    "os-release": ["cat", "/etc/os-release"],
    "cpu": ["lscpu"],
    "memory": ["free", "-m"],
    "pci-display": ["lspci", "-nnk"],
    "vulkan": ["vulkaninfo", "--summary"],
    "opengl": ["eglinfo", "-B"],
    "mesa": ["pkg-config", "--modversion", "gl", "vulkan", "egl"],
    "outputs": ["wlr-randr"],
    "drm": ["drm_info"],
}


def home(env):
    return Path(env.get("HOME") or Path.home())


def log_dir(env):
    if explicit := env.get("STILRA_LOG_DIR"):
        return Path(explicit)

    state = env.get("XDG_STATE_HOME")

    return (Path(state) if state else home(env) / ".local/state") / "stilra/logs"


def config_dir(env):
    root = env.get("XDG_CONFIG_HOME")
    return (Path(root) if root else home(env) / ".config") / "stilra"


def window(directory):
    """Return (start, end) wall seconds of the capture, padded."""
    end = max(
        (path.stat().st_mtime for path in directory.rglob("*") if path.is_file()),
        default=directory.stat().st_mtime,
    )
    start = end - 300

    try:
        duration = json.loads((directory / "capture.json").read_text())["duration_ns"]
        start = end - duration / 1e9
    except (OSError, ValueError, KeyError, TypeError):
        pass

    return start - PAD_SECONDS, end + PAD_SECONDS


def trim(path, start, end):
    """Keep log rows inside the window; rows without a wall stamp follow their predecessor."""
    keep = False
    rows = []

    with path.open(errors="replace") as stream:
        for row in stream:
            if match := WALL.match(row):
                keep = start <= float(match.group(1)) <= end

            if keep:
                rows.append(row)

    return "".join(rows)


def run(command, timeout=10):
    if shutil.which(command[0]) is None:
        return None

    try:
        result = subprocess.run(
            command, capture_output=True, text=True, timeout=timeout, stdin=subprocess.DEVNULL
        )
    except (OSError, subprocess.SubprocessError):
        return None

    return (result.stdout + result.stderr).strip() or None


def system_info(env):
    sections = {}

    for name, command in SYSTEM_COMMANDS.items():
        if (text := run(command)) is not None:
            sections[name] = text

    return sections


def journal(start, end):
    def stamp(value):
        return time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(value))

    window = ["--since", stamp(start), "--until", stamp(end), "--no-pager", "-o", "short-precise"]
    yield "journal-user.txt", run(["journalctl", "--user", *window], 30)
    yield "journal-kernel.txt", run(["journalctl", "-k", *window], 30)


def ctl_path(env):
    """The compositor control socket, as `stilra` finds it."""
    if explicit := env.get("STILRA_CTL"):
        return explicit

    display = env.get("WAYLAND_DISPLAY")

    if not display:
        return None

    if os.path.isabs(display):
        return f"{display}.stilra-ctl"

    runtime = env.get("XDG_RUNTIME_DIR")

    return f"{runtime}/{display}.stilra-ctl" if runtime else None


def hdr_report(env):
    """The HDR report the running compositor gives on its socket, else the last it saved."""
    reason = "no control socket"
    path = ctl_path(env)

    if path:
        try:
            with socket.socket(socket.AF_UNIX) as client:
                client.settimeout(20)
                client.connect(path)
                client.sendall(b"report\n")
                client.shutdown(socket.SHUT_WR)
                reply = b""

                while chunk := client.recv(65536):
                    reply += chunk

            text = reply.decode(errors="replace")

            if text.startswith("ok ") and text[3:].strip():
                return text[3:]

            reason = text.strip() or "empty reply"
        except OSError as error:
            reason = str(error)

    try:
        saved = (log_dir(env) / "hdr-report.txt").read_text(errors="replace")
    except OSError:
        return f"hdr report unavailable: {reason}\n"

    return f"# live report failed ({reason}); last saved report follows\n{saved}"


def entries(directory, env, start, end):
    """Yield (archive name, bytes) for everything worth uploading."""
    root = directory.name
    yield "hdr-report.txt", hdr_report(env).encode()

    for path in sorted(directory.rglob("*")):
        if path.is_file() and not path.is_symlink():
            yield f"{root}/{path.relative_to(directory)}", path.read_bytes()

    logs = log_dir(env)

    for path in sorted(logs.glob("*.log*") if logs.is_dir() else []):
        if LOG_NAME.fullmatch(path.name) and path.is_file():
            try:
                yield f"logs/{path.name}", trim(path, start, end).encode()
            except OSError:
                continue

    system = system_info(env)

    if system:
        text = "\n\n".join(f"== {name}\n{body}" for name, body in system.items())
        yield "system/system.txt", text.encode()

    for name in ("config.managed", "config", "config.local"):
        path = config_dir(env) / name

        try:
            yield f"system/config/{name}", path.read_bytes()
        except OSError:
            continue

    for name, text in journal(start, end):
        if text is not None:
            yield f"system/{name}", text.encode()


def prune(directory, keep=KEEP):
    zips = sorted(
        (path for path in directory.glob(f"{PREFIX}*{SUFFIX}") if path.is_file()),
        key=lambda path: (path.stat().st_mtime_ns, path.name),
        reverse=True,
    )

    for expired in zips[keep:]:
        expired.unlink(missing_ok=True)


def bundle(directory, env=None, out_dir=None):
    """Zip `directory` plus logs and system info into $HOME; return the zip path."""
    env = os.environ if env is None else env
    directory = Path(directory)
    out_dir = Path(out_dir) if out_dir else home(env)
    start, end = window(directory)
    stamp = time.strftime("%Y%m%dT%H%M%S", time.gmtime())
    target = out_dir / f"{PREFIX}{stamp}-{directory.name[-6:]}{SUFFIX}"
    partial = target.with_name(target.name + ".part")
    fd = os.open(partial, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)

    try:
        with os.fdopen(fd, "wb") as stream:
            with zipfile.ZipFile(stream, "w", zipfile.ZIP_DEFLATED) as archive:
                for name, data in entries(directory, env, start, end):
                    # Session segments are already zstd frames: deflating them only burns CPU.
                    stored = zipfile.ZIP_STORED if name.endswith(".seg") else zipfile.ZIP_DEFLATED
                    archive.writestr(name, data, compress_type=stored)

        os.chmod(partial, 0o600)
        partial.replace(target)
    except BaseException:
        partial.unlink(missing_ok=True)
        raise

    prune(out_dir)

    if target.stat().st_size > WARN_BYTES:
        print(f"stilra-profile: warning: {target} exceeds 200 MiB", file=sys.stderr)

    return target


def notify(message):
    """Best-effort desktop notification; never blocks or raises."""
    if shutil.which("notify-send") is None:
        return

    try:
        subprocess.Popen(
            ["notify-send", "-t", "5000", "Stilra profile", message],
            stdin=subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        )
    except OSError:
        pass


def publish(directory, env=None):
    """Bundle and announce; failure to zip must never lose the capture."""
    try:
        target = bundle(directory, env)
    except (OSError, ValueError, zipfile.BadZipFile) as error:
        print(f"stilra-profile: zip failed: {error}", file=sys.stderr)
        return None

    notify(f"Profile zip: {target}")

    return target
