"""Flows for small compositor protocols: decoration, buffers, hints, dialogs, timing."""

import subprocess as sp

from flow_session import HELPER, line, session


def fifo(size="320x240"):
    with session("--refresh", "120", "--size", size) as s:
        client = s.process([HELPER, "75", "presentation", "fifo"], stderr=sp.PIPE)
        _, output = client.communicate()
        assert client.returncode == 0, output
        rows = [row.split() for row in output.splitlines() if row.startswith(b"presented ")]
        assert [int(row[1]) for row in rows] == [1, 2], output
        assert int(rows[1][4]) > int(rows[0][4]), rows
        s.finish()
        return int(rows[1][2]) - int(rows[0][2])


def commit_timing(size="320x240"):
    with session("--refresh", "120", "--size", size) as s:
        client = s.process([HELPER, "75", "presentation", "timed"], stderr=sp.PIPE)
        deadline = int(line(client.stderr, b"^deadline ").split()[1])
        presented = int(line(client.stderr, b"^presented 1 ").split()[2])
        assert presented >= deadline, (presented, deadline)
        assert client.wait() == 0
        s.finish()
        return presented - deadline


def timed_tree(size="320x240"):
    with session("--refresh", "120", "--size", size) as s:
        client = s.process([HELPER, "75", "presentation", "timed-tree"], stderr=sp.PIPE)
        _, output = client.communicate()
        assert client.returncode == 0, output
        deadline = int(
            next(row.split()[1] for row in output.splitlines() if row.startswith(b"deadline "))
        )
        rows = [row.split() for row in output.splitlines() if row.startswith(b"presented ")]
        assert b"discarded 4" in output.splitlines(), output
        assert rows.pop()[1] == b"5", output
        assert sorted(int(row[1]) for row in rows) == [1, 2], output
        assert all(int(row[2]) >= deadline for row in rows), (deadline, rows)
        assert rows[0][4] == rows[1][4], rows
        s.finish()
        return int(rows[0][2]) - deadline
