"""Run one sandboxed worker and report its exit code with the CPU time its process tree used."""

import os
import subprocess
import threading


def run(argv, *, env, stdout, stderr, timeout):
    """(exit code, CPU seconds, timed out); 124 after a kill at `timeout` seconds.

    `wait4` returns the rusage of the sandbox and every descendant it reaped, so the CPU
    seconds cover the whole desktop the worker ran, not just the Python driver.
    """
    process = subprocess.Popen(argv, env=env, stdout=stdout, stderr=stderr)
    expired = threading.Event()

    def kill():
        expired.set()
        process.kill()

    timer = threading.Timer(timeout, kill)
    timer.start()

    try:
        _, status, usage = os.wait4(process.pid, 0)
    finally:
        timer.cancel()

    # Popen must not wait for a child this function already reaped.
    process.returncode = os.waitstatus_to_exitcode(status)
    cpu = usage.ru_utime + usage.ru_stime

    if expired.is_set():
        return 124, cpu, True

    return process.returncode, cpu, False
