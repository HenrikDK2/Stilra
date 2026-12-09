"""Virtual clock for journey cases: skip idle stretches instead of waiting them out.

Stilra processes built by `cargo flow-build` (feature `stilra-sys/virtual-time`) read
monotonic time as CLOCK_MONOTONIC plus a shared, only-growing offset from the page this
module creates (layout in libs/platform/sys/src/vclock.rs), and publish their earliest
armed timer deadline there. Time therefore runs at least at real speed; this module only
ever moves it forward.

The controller (`python3 vclock.py serve PAGE`, a separate process inside the sandbox) skips
time only while the harness waits inside `deadline()` or `advance()` and the whole sandbox is
quiescent: two scans of every task in the pid namespace, `QUIET_S` apart, find no task
runnable or in uninterruptible sleep and no task that ran in between (unchanged schedstat
run counts). Socket writes wake their readers synchronously, so this also proves no Wayland
or D-Bus message is in flight and no worker thread is busy, third-party clients included.
A skip lands on the earliest of every process's next deadline and the harness's own, so
product timers fire in order; a negative probe's deadline expires in milliseconds.
"""

import ctypes
import mmap
import os
import signal
import struct
from collections import Counter
from contextlib import contextmanager
import sys
import threading
import time
from pathlib import Path

ENV = "STILRA_VCLOCK"
MAGIC = struct.unpack(">I", b"VCLK")[0]
PAGE = 8192
GENERATION, OFFSET, HARNESS, EPOCH, SLOTS, SLOT = 4, 8, 16, 24, 64, 16
SYS_FUTEX, FUTEX_WAIT, FUTEX_WAKE = 202, 0, 1
# Both scans must agree across this gap. It also covers short real-time timers of clients
# the clock cannot see, such as foot's delayed rendering (up to one 60 Hz frame).
QUIET_S = 0.03
_libc = ctypes.CDLL(None, use_errno=True)
# The real clock, kept before `start` points `time.monotonic[_ns]` at virtual time.
REAL_NS, REAL_S = time.monotonic_ns, time.monotonic


class Timespec(ctypes.Structure):
    _fields_ = [("seconds", ctypes.c_long), ("nanoseconds", ctypes.c_long)]


def futex(word, operation, value, timeout):
    """futex(2) on a shared (not private) word; arguments typed for the 64-bit ABI."""
    _libc.syscall(
        ctypes.c_long(SYS_FUTEX),
        ctypes.c_void_p(ctypes.addressof(word)),
        ctypes.c_int(operation),
        ctypes.c_uint32(value),
        timeout,
    )


class Page:
    def __init__(self, path, create=False):
        with open(path, "r+b" if not create else "w+b") as file:
            if create:
                file.truncate(PAGE)

            self.map = mmap.mmap(file.fileno(), PAGE)

        if create:
            struct.pack_into("=I", self.map, 0, MAGIC)

        self.generation = ctypes.c_uint32.from_buffer(self.map, GENERATION)

    def u64(self, at):
        return struct.unpack_from("=Q", self.map, at)[0]

    def set_u64(self, at, value):
        struct.pack_into("=Q", self.map, at, value)

    def now(self):
        return REAL_NS() + self.u64(OFFSET)

    def wait(self, seen, seconds):
        """Park until the generation changes from `seen` or `seconds` of real time pass."""
        timeout = Timespec(int(seconds), int(seconds % 1 * 1e9))
        futex(self.generation, FUTEX_WAIT, seen, ctypes.byref(timeout))

    def skip_to(self, target):
        """Move virtual time forward to `target` and wake every process to re-arm."""
        offset = self.u64(OFFSET) + max(0, target - self.now())
        self.set_u64(OFFSET, offset)
        self.generation.value += 1
        futex(self.generation, FUTEX_WAKE, 2**31 - 1, None)

    def slots(self):
        """(pid, loops inside a dispatch, earliest deadline) of live processes; frees the
        slots of exited ones."""
        for at in range(SLOTS, PAGE, SLOT):
            pid, busy, deadline = struct.unpack_from("=IIQ", self.map, at)

            if not pid:
                continue

            if not os.path.exists(f"/proc/{pid}"):
                struct.pack_into("=IIQ", self.map, at, 0, 0, 0)
            else:
                yield pid, busy, deadline

    def dispatching(self):
        return [pid for pid, busy, _ in self.slots() if busy]

    def deadlines(self):
        return (deadline for _, _, deadline in self.slots() if deadline)


def tasks(exclude):
    """(tid, state, run count) of every task in this pid namespace except `exclude`."""
    for pid in os.listdir("/proc"):
        if not pid.isdigit() or int(pid) == exclude:
            continue

        try:
            tids = os.listdir(f"/proc/{pid}/task")
        except OSError:
            continue

        for tid in tids:
            base = f"/proc/{pid}/task/{tid}/"

            try:
                stat = Path(base + "stat").read_bytes()
                runs = Path(base + "schedstat").read_bytes().split()[2]
            except OSError:
                continue

            yield tid, stat[stat.rindex(b")") + 2 : stat.rindex(b")") + 3], runs


def idle(page, exclude, busy):
    """Every Stilra event loop parked and the whole sandbox quiescent, checked both ways."""
    for check in (lambda: not page.dispatching(), lambda: quiescent(exclude, busy)) * 2:
        if not check():
            busy.update(f"{comm(pid)} (dispatch)" for pid in page.dispatching())
            return False

    return True


def quiescent(exclude, busy):
    first = set(tasks(exclude))

    if running := [tid for tid, state, _ in first if state in (b"R", b"D")]:
        busy.update(comm(tid) for tid in running)
        return False

    time.sleep(QUIET_S)
    second = set(tasks(exclude))
    busy.update(comm(tid) for tid, *_ in first ^ second)

    return second == first


def comm(tid):
    try:
        return Path(f"/proc/{tid}/comm").read_text().strip()
    except OSError:
        return "?"


def serve(path):
    page = Page(path)
    me = os.getpid()
    busy = Counter()
    skips = skipped = 0
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(0))

    try:
        while True:
            epoch = page.u64(EPOCH)

            if not page.u64(HARNESS) or not idle(page, me, busy):
                time.sleep(0.002)
                continue

            # The harness may have moved its deadline during the scans: only a deadline
            # that held across them counts.
            harness = page.u64(HARNESS)

            if page.u64(EPOCH) != epoch or not harness or harness <= page.now():
                continue

            target = min([harness, *(d for d in page.deadlines() if d > page.now())])

            if target > page.now():
                skipped += target - page.now()
                skips += 1
                page.skip_to(target)
    finally:
        top = ", ".join(f"{name} {count}" for name, count in busy.most_common(6))
        line = f"vclock skips={skips} skipped={skipped / 1e9:.1f}s busy: {top}"
        print(line, file=sys.stderr)

        # JOURNEY_VCLOCK_STATS=<file> collects one line per run, e.g. to tune a conversion.
        if stats := os.environ.get("JOURNEY_VCLOCK_STATS"):
            with open(stats, "a") as file:
                file.write(line + "\n")


class Harness:
    """The harness side: virtual alarms raising TimeoutError, and virtual sleeps.

    The alarm thread signals SIGUSR2 (SIGALRM stays the real backstop); the handler raises
    only while the armed deadline has passed, so a delivery that races `restore_alarm` is
    dropped instead of escaping into unrelated code.
    """

    def __init__(self, path):
        self.page = Page(path)
        self.alarm = 0
        self.fired = 0
        # Nesting depth of regions where an expired alarm may raise (never restores).
        self.interruptible = 0
        self.until = 0
        self.lock = threading.Lock()
        signal.signal(signal.SIGUSR2, self.expire)
        threading.Thread(target=self.watch, name="vclock-alarm", daemon=True).start()

    def expire(self, *_):
        if self.interruptible and self.alarm and self.page.now() >= self.alarm:
            raise TimeoutError("journey virtual deadline expired")

    @contextmanager
    def region(self):
        """Code an expired alarm may interrupt; arming and restoring stay outside it."""
        self.interruptible += 1

        # SIGUSR2 is blocked from leaving the region until `restore_alarm`, so an expiry that
        # comes late stays pending and finds the alarm restored. One handled just before the
        # block still raises here, inside the caller's handling, and the depth still drops.
        try:
            try:
                self.expire()
                yield
            finally:
                signal.pthread_sigmask(signal.SIG_BLOCK, {signal.SIGUSR2})
        finally:
            self.interruptible -= 1

    def publish(self):
        wants = [value for value in (self.alarm, self.until) if value]
        self.page.set_u64(HARNESS, min(wants, default=0))
        self.page.set_u64(EPOCH, self.page.u64(EPOCH) + 1)

    def set_alarm(self, seconds):
        """Arm the virtual alarm `seconds` ahead, never later than an enclosing one; return
        the enclosing deadline (0 for none) for `restore_alarm`."""
        with self.lock:
            previous = self.alarm
            deadline = self.page.now() + int(seconds * 1e9)
            self.alarm = min(deadline, previous) if previous else deadline
            self.publish()

        return previous

    def restore_alarm(self, deadline):
        with self.lock:
            self.alarm = deadline
            self.publish()

        signal.pthread_sigmask(signal.SIG_UNBLOCK, {signal.SIGUSR2})

    def watch(self):
        while True:
            seen = self.page.generation.value
            self.page.wait(seen, 1.0)

            with self.lock:
                if self.alarm and self.alarm != self.fired and self.page.now() >= self.alarm:
                    self.fired = self.alarm
                    # Aimed at the main thread, which blocks it while restoring.
                    signal.pthread_kill(threading.main_thread().ident, signal.SIGUSR2)

    def sleep(self, seconds):
        """Let `seconds` of virtual time pass; at most that much real time."""
        with self.lock:
            self.until = self.page.now() + int(seconds * 1e9)
            self.publish()

        try:
            while (left := self.until - self.page.now()) > 0:
                self.page.wait(self.page.generation.value, left / 1e9)
        finally:
            with self.lock:
                self.until = 0
                self.publish()


ACTIVE = None
# Cases converted to the virtual clock; every other case keeps real time.
# `windows` waits for the commit fast path verify (state/commit_fast.rs) to hold under skips:
# on Vulkan the full commit dirtied a window the fast path predicted clean in 1 of ~7 runs.
CASES = {"window-handle-damage", "window-move-trails", "notification-expiry", "profile-key"}


def options():
    """Worker options carrying JOURNEY_VCLOCK(_STATS) past the sandbox's clean environment."""
    return [
        f"--{key.lower().replace('_', '-')}={os.environ[key]}"
        for key in ("JOURNEY_VCLOCK", "JOURNEY_VCLOCK_STATS")
        if key in os.environ
    ]


def configure(arguments):
    """Worker side of `options`."""
    for argument in arguments:
        for key in ("JOURNEY_VCLOCK_STATS", "JOURNEY_VCLOCK"):
            prefix = f"--{key.lower().replace('_', '-')}="

            if argument.startswith(prefix):
                os.environ[key] = argument.removeprefix(prefix)
                break


def enabled(cases, env):
    """Virtual time for converted cases, unless JOURNEY_VCLOCK=0 or the run measures real
    pacing (the fake-KMS trace of wide Vulkan variants)."""
    return (
        os.environ.get("JOURNEY_VCLOCK", "1") != "0"
        and set(cases) <= CASES
        and "WM_TEST_KMS_TRACE" not in env
    )


def start(stack, root, env, child):
    """Create the page, start the controller and point the session at the clock."""
    global ACTIVE
    path = root / "vclock"
    Page(path, create=True)
    env[ENV] = str(path)
    stats = {key: os.environ[key] for key in ("JOURNEY_VCLOCK_STATS",) if key in os.environ}
    child(stack, [sys.executable, __file__, "serve", str(path)], env | stats, stderr=sys.stderr)
    ACTIVE = Harness(path)
    # Harness timestamps compared with product log stamps (`mono_ns=`) must share their
    # clock; `time.sleep` stays real, so cases call `vclock.sleep`. threading and subprocess
    # bound the real functions at import and keep real timeouts.
    time.monotonic_ns = ACTIVE.page.now
    time.monotonic = monotonic


def monotonic():
    """`time.monotonic` for journey cases, in virtual seconds on the virtual clock."""
    return REAL_S() if ACTIVE is None else ACTIVE.page.now() / 1e9


def sleep(seconds):
    """`time.sleep` for journey cases: virtual when the case runs on the virtual clock."""
    if ACTIVE is None:
        time.sleep(seconds)
    else:
        ACTIVE.sleep(seconds)


@contextmanager
def window(seconds):
    """A wait that ends in TimeoutError after `seconds`: virtual on the virtual clock.

    For blocking calls with their own real timeout (a D-Bus receive): the virtual alarm
    raises the same TimeoutError once the desktop has nothing left to do before then.
    """
    if ACTIVE is None:
        yield
        return

    outer = ACTIVE.set_alarm(seconds)

    try:
        with ACTIVE.region():
            yield
    finally:
        ACTIVE.restore_alarm(outer)


def next_event(events, seconds, accept=lambda name: True):
    """First accepted name from a DirectoryEvents watch within `seconds`, else None.

    On the virtual clock the window is virtual: the controller skips to its end once the
    desktop is quiescent. An enclosing deadline that expires meanwhile still raises.
    """
    if ACTIVE is None:
        return next((name for name in events.names(timeout=seconds) if accept(name)), None)

    outer = ACTIVE.set_alarm(seconds)

    # The alarm can be handled as late as the restore, so the restore sits inside the try:
    # a name arriving with the window's end is dropped and the caller looks again.
    try:
        try:
            with ACTIVE.region():
                return next(name for name in events.names() if accept(name))
        finally:
            ACTIVE.restore_alarm(outer)
    except TimeoutError:
        if outer and ACTIVE.page.now() >= outer:
            raise

        return None


if __name__ == "__main__":
    serve(sys.argv[2])
