#!/usr/bin/env python3
"""Forward Xwayland's displayfd newline after the test has mapped an X window."""

import os
import socket
import sys

args = sys.argv[1:]
index = args.index("-displayfd") + 1
original = int(args[index])
read, write = os.pipe()
if os.fork() == 0:
    for name in os.listdir("/proc/self/fd"):
        fd = int(name)
        if fd > 2 and fd not in (read, original):
            try:
                os.close(fd)
            except OSError:
                pass
    with os.fdopen(read, "rb") as source:
        number = source.readline()
    with socket.socket(socket.AF_UNIX) as barrier:
        os.write(original, number.rstrip(b"\n"))
        barrier.connect(os.path.join(os.environ["XDG_RUNTIME_DIR"], "ready-sync"))
        if barrier.recv(1):
            os.write(original, b"\n")
            barrier.sendall(b"!")
    os._exit(0)

os.close(read)
os.close(original)
os.set_inheritable(write, True)
args[index] = str(write)
os.execv(os.environ["WM_REAL_XWAYLAND"], ["Xwayland", *args])
