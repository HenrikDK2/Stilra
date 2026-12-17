"""Shared target directories, symlinked inputs, concurrent launches and unrelated output preservation."""

import os
import shutil
import subprocess
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path


def rewrite(path, text):
    before = path.stat()
    path.write_text(text)
    os.utime(path, ns=(before.st_atime_ns, before.st_mtime_ns))


def check(source, root, base, call, environment, real_cargo, timing):
    outside = base / "outside"
    timing.group("shared-targets")
    second = base / "second root"
    second.mkdir()
    for name in ("tools", "libs", ".cargo", "nix"):
        shutil.copytree(root / name, second / name)
    for name in ("Cargo.toml", "Cargo.lock"):
        shutil.copy2(root / name, second / name)
    shared = {
        "CARGO_TARGET_DIR": str(base / "shared final"),
        "CARGO_BUILD_BUILD_DIR": str(base / "shared intermediate"),
    }
    for path in (root, second, root):
        data, _, _ = call(path=path, extra=shared)
        assert data["manifest"] == str(path / "tools/dev"), data
    native_a = shared | {"CARGO_TARGET_DIR": str(base / "native final a")}
    native_b = shared | {"CARGO_TARGET_DIR": str(base / "native final b")}
    for path, target in ((root, native_a), (second, native_b)):
        assert call(path=path, extra=target)[0]["manifest"] == str(path / "tools/dev")
        assert not call(path=path, extra=target)[1]
    assert call(extra=native_a)[0]["manifest"] == str(root / "tools/dev")
    assert not call(extra=native_a)[1]

    timing.group("symlink-and-artifact-validation")
    piece = root / "tools/dev/src/piece.rs"
    piece_target = piece.with_name("linked.rs")
    piece_target.write_text(piece.read_text())
    piece.unlink()
    piece.symlink_to(piece_target.name)
    assert call()[0]["piece"] == "piece-two"
    rewrite(piece_target, 'pub const VALUE: &str = "linked-value";\n')
    assert call()[0]["piece"] == "linked-value"
    piece_target.unlink()
    assert not call(status=101)[2].stdout
    piece_target.write_text('pub const VALUE: &str = "linked-value";\n')
    executable = Path(call()[0]["exe"])
    executable.unlink()
    executable.symlink_to(source / "tools/launch/tests/fixtures/launcher-poison.sh")
    assert call()[0]["piece"] == "linked-value", "untrusted output was executed"
    timing.group("concurrent-launches")

    def concurrent(path):
        with timing.launch("dev", None, 0) as measurement:
            result = subprocess.run(
                [str(path / "tools/scripts/dev/stilra-dev")],
                cwd=outside,
                env=environment | shared,
                text=True,
                capture_output=True,
                check=False,
            )
            measurement.exit_code = result.returncode
            assert result.returncode == 0, result.stderr
            assert "manifest=" + str(path / "tools/dev") in result.stdout, result.stdout

    with ThreadPoolExecutor(max_workers=2) as pool:
        list(pool.map(concurrent, (root, second, root, second)))
    timing.group("unrelated-and-release-preservation")
    with timing.cargo(["build"]):
        subprocess.run(
            [real_cargo, "build", "--quiet", "--locked", "-p", "fixture-unrelated"],
            cwd=root,
            env=environment,
            check=True,
        )
    unrelated = root / ".target/debug/fixture-unrelated"
    unrelated_before = unrelated.stat()
    with timing.cargo(["build", "--release"]):
        subprocess.run(
            [
                real_cargo,
                "build",
                "--quiet",
                "--locked",
                "--release",
                "-p",
                "stilra-dev",
            ],
            cwd=root,
            env=environment,
            check=True,
        )
    release = root / ".target/release/stilra-dev"
    before = release.stat()
    rewrite(root / "tools/dev/src/piece.rs", 'pub const VALUE: &str = "piece-three";\n')
    assert call()[0]["piece"] == "piece-three"
    after = release.stat()
    assert (before.st_ino, before.st_mtime_ns, before.st_ctime_ns, before.st_size) == (
        after.st_ino,
        after.st_mtime_ns,
        after.st_ctime_ns,
        after.st_size,
    ), "release output changed"
    assert unrelated.stat() == unrelated_before, "unrelated workspace output changed"
