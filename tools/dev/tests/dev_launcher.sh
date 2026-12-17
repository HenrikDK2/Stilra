#!/usr/bin/env bash
# Real Cargo fixtures exercise cache validity without building product crates or using the network.
set -euo pipefail
source_root=$(cd "$(dirname "${BASH_SOURCE[0]}")/../../.." && pwd)
python3 - "$source_root" <<'PY'
import json
import os
import runpy
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

source = Path(sys.argv[1])
timing = runpy.run_path(str(source / "tools/launch/tests/fixtures/launcher_timing.py"))["Timing"]()
real_cargo = shutil.which("cargo")
assert real_cargo, "Cargo is required by the launcher regression"
with timing, tempfile.TemporaryDirectory(prefix="stilra-launcher-") as temporary:
    base = Path(temporary)
    root = base / "repo with spaces"
    outside = base / "outside"
    outside.mkdir()
    proxy = base / "bin"
    proxy.mkdir()
    log = base / "cargo.log"
    (proxy / "cargo").symlink_to(source / "tools/launch/tests/fixtures/launcher-cargo.sh")
    environment = {key: value for key, value in os.environ.items()
                   if not key.startswith(("CARGO_", "RUSTC", "RUSTFLAGS", "STILRA_"))}
    if "CARGO_HOME" in os.environ:
        environment["CARGO_HOME"] = os.environ["CARGO_HOME"]
    # Hosts whose default rustup toolchain is not the pin (cloud containers) select it as tools/scripts/dev/cloud-env does.
    environment.update(RUSTUP_TOOLCHAIN=os.environ.get("RUSTUP_TOOLCHAIN") or (source / "nix/rust-toolchain.toml").read_text().split('channel = "')[1].split('"')[0], PATH=str(proxy) + os.pathsep + os.environ["PATH"],
                       CARGO_NET_OFFLINE="true", LAUNCHER_TEST_LOG=str(log),
                       LAUNCHER_TEST_CARGO=real_cargo)

    def workspace(path):
        for directory in ("tools/scripts/dev/lib", ".cargo", "nix"):
            (path / directory).mkdir(parents=True)
        for name in ("stilra-dev", "stilra-bench", "stilra-launch", "lib/launcher_cache.py", "lib/launcher_inputs.py", "lib/launcher_graph.py", "lib/launcher_artifacts.py"):
            shutil.copy2(source / "tools/scripts/dev" / name, path / "tools/scripts/dev" / name)
        shutil.copy2(source / ".cargo/config.toml", path / ".cargo/config.toml")
        shutil.copy2(source / "nix/rust-toolchain.toml", path / "nix/rust-toolchain.toml")
        (path / "Cargo.toml").write_text('[workspace]\nmembers = ["libs/support/fixtures", "libs/support/score", "tools/bench", "tools/common", "tools/dev", "tools/launch", "tools/unrelated"]\nresolver = "3"\n[workspace.package]\nversion = "0.1.0"\nedition = "2024"\n[workspace.lints.rust]\nunsafe_code = "forbid"\n')
        asset = path / "libs/platform/keymap/src/us-de.xkb"
        asset.parent.mkdir(parents=True)
        asset.write_text("keymap-one")
        shutil.copytree(source / "libs/support/score", path / "libs/support/score")
        shutil.copytree(source / "libs/support/fixtures", path / "libs/support/fixtures")
        for tool in ("dev", "bench", "launch", "common"):
            package = path / "tools" / tool
            (package / "src").mkdir(parents=True)
            shutil.copy2(source / "tools" / tool / "Cargo.toml", package / "Cargo.toml")
            if tool == "common":
                (package / "src/lib.rs").write_text('pub const VALUE: &str = "common-one";\n')
                continue
            code = '#![allow(unexpected_cfgs)]\nmod piece;\nfn main() {\n'
            code += 'let args: Vec<String> = std::env::args().skip(1).collect();\n'
            code += 'println!("args={args:?}");\n'
            code += 'println!("cwd={}", std::env::current_dir().unwrap().display());\n'
            code += 'println!("exe={}", std::env::current_exe().unwrap().display());\n'
            code += 'println!("manifest={}", env!("CARGO_MANIFEST_DIR"));\n'
            code += 'println!("piece={}", piece::VALUE);\n'
            code += 'println!("common={}", stilra_tool_common::VALUE);\n'
            code += 'println!("flag={}", cfg!(launcher_fixture));\n'
            code += 'println!("compile_env={}", option_env!("LAUNCHER_COMPILE_VALUE").unwrap_or("unset"));\n'
            if tool == "bench":
                code += 'println!("asset={}", include_str!("../../../libs/platform/keymap/src/us-de.xkb"));\n'
            code += 'if args.first().is_some_and(|arg| arg == "fail") { std::process::exit(23); }\n}\n'
            (package / "src/main.rs").write_text(code)
            (package / "src/piece.rs").write_text('pub const VALUE: &str = "piece-one";\n')
        unrelated = path / "tools/unrelated"
        (unrelated / "src").mkdir(parents=True)
        (unrelated / "Cargo.toml").write_text('[package]\nname="fixture-unrelated"\nversion="0.1.0"\nedition="2024"\n[lints]\nworkspace=true\n')
        (unrelated / "src/main.rs").write_text('fn main() {}\n')
        with timing.cargo(["generate-lockfile"]):
            lock = subprocess.run([real_cargo, "generate-lockfile", "--offline"], cwd=path,
                                  env=environment, text=True, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            assert lock.returncode == 0, ("generate-lockfile", lock.returncode, lock.stderr)

    def call(tool="dev", extra=None, args=(), path=root, status=0):
        log.write_text("")
        with timing.launch(tool, log, status) as measurement:
            result = subprocess.run([str(path / "tools/scripts/dev" / ("stilra-" + tool)), *args],
                                    cwd=outside, env=environment | (extra or {}), text=True, capture_output=True)
            measurement.exit_code = result.returncode
            assert result.returncode == status, (tool, result.returncode, result.stdout, result.stderr)
            fields = dict(line.split("=", 1) for line in result.stdout.splitlines() if "=" in line)
            return fields, log.read_text().splitlines(), result

    def rewrite(path, text):
        before = path.stat()
        path.write_text(text)
        os.utime(path, ns=(before.st_atime_ns, before.st_mtime_ns))

    def stamp(path, tool="dev"):
        files = list((path / ".stilra-launchers").glob("*/" + tool + ".json"))
        assert files, ("missing validation stamp", path, tool)
        return json.loads(files[0].read_text())

    timing.group("workspace")
    workspace(root)
    timing.group("launch-contracts")
    for tool in ("dev", "bench", "launch"):
        data, commands, _ = call(tool, args=("two words", "", "*", "--flag"))
        assert data["cwd"] == str(outside)
        assert data["args"] == '["two words", "", "*", "--flag"]'
        assert commands.count("build") == 1, commands
        assert stamp(root / ".target", tool)["eligible"]
        assert not call(tool)[1], "warm launch must not invoke Cargo"
        for target in (str(base / "private target"), "private relative"):
            data, commands, _ = call(tool, {"CARGO_TARGET_DIR": target})
            expected = Path(target) if Path(target).is_absolute() else root / target
            assert data["exe"] == str(expected / "debug" / ("stilra-" + tool))
            assert not call(tool, {"CARGO_TARGET_DIR": target})[1]
        _, commands, result = call(tool, {"STILRA_" + tool.upper() + "_BIN": "/bin/bash",
                                         "RUSTC": "/missing/compiler"},
                                  ("-c", 'printf "cwd=%s\\narg=<%s>\\n" "$PWD" "$1"; exit 23',
                                   "override", "two words"), status=23)
        assert not commands and "arg=<two words>" in result.stdout and str(outside) in result.stdout
    assert call(args=("fail",), status=23)[0]["piece"] == "piece-one"

    timing.group("input-invalidation")
    for name in ("Cargo.toml", "tools/dev/Cargo.toml", ".cargo/config.toml", "Cargo.lock"):
        executable = Path(call()[0]["exe"])
        before = executable.stat()
        path = root / name
        rewrite(path, path.read_text() + "\n# launcher semantic no-op\n")
        _, commands, _ = call()
        assert "clean" not in commands, ("semantic no-op forced a clean", name, commands)
        assert executable.stat() == before, ("semantic no-op recompiled", name)
        assert not call()[1]
    before = Path(call()[0]["exe"]).stat()
    data, commands, _ = call(extra={"LAUNCHER_UNUSED": "changed"})
    assert "clean" not in commands and Path(data["exe"]).stat() == before
    assert not call(extra={"LAUNCHER_UNUSED": "changed"})[1]
    cargo_directory = base / "directory candidate"
    (cargo_directory / "cargo").mkdir(parents=True)
    custom_path = {"PATH": str(cargo_directory) + os.pathsep + environment["PATH"]}
    data, commands, _ = call(extra=custom_path)
    assert "clean" not in commands and data["piece"] == "piece-one"
    assert not call(extra=custom_path)[1]
    rewrite(root / "tools/dev/src/piece.rs", 'pub const VALUE: &str = "piece-two";\n')
    data, commands, _ = call()
    assert data["piece"] == "piece-two" and "clean" in commands
    assert not call()[1]
    rewrite(root / "libs/platform/keymap/src/us-de.xkb", "keymap-two")
    assert call("bench")[0]["asset"] == "keymap-two"
    rewrite(root / "tools/common/src/lib.rs", 'pub const VALUE: &str = "common-two";\n')
    for tool in ("dev", "bench", "launch"):
        assert call(tool)[0]["common"] == "common-two"

    timing.group("missing-inputs-and-environment")
    removed = root / "tools/dev/src/piece.rs"
    contents = removed.read_text()
    removed.unlink()
    assert not call(status=101)[2].stdout
    removed.write_text(contents)
    assert call()[0]["piece"] == "piece-two"
    removed = root / "Cargo.lock"
    contents = removed.read_text()
    removed.unlink()
    assert not call(status=101)[2].stdout
    removed.write_text(contents)
    call()
    data, _, _ = call(extra={"LAUNCHER_COMPILE_VALUE": "updated"})
    assert data["compile_env"] == "updated"
    assert not call(extra={"LAUNCHER_COMPILE_VALUE": "updated"})[1]

    timing.group("configuration-selection")
    custom = {"RUSTFLAGS": "--cfg=launcher_fixture"}
    assert call(extra=custom)[0]["flag"] == "true"
    assert not stamp(root / ".target")["eligible"]
    assert call(extra=custom)[1].count("build") == 1
    assert call()[0]["flag"] == "false"
    config = root / ".cargo/config.toml"
    original = config.read_text()
    config.write_text(original.replace('"force-frame-pointers=yes"', '"force-frame-pointers=yes", "--cfg=launcher_fixture"'))
    assert call()[0]["flag"] == "true"
    assert not stamp(root / ".target")["eligible"]
    config.write_text(original)
    assert call()[0]["flag"] == "false"
    config.write_text(original.replace('target-dir = ".target"', 'target-dir = "config selected"'))
    data, _, _ = call()
    assert data["exe"] == str(root / "config selected/debug/stilra-dev")
    assert stamp(root / "config selected")["eligible"]
    assert not call()[1]
    config.write_text(original)
    data, _, _ = call(extra={"CARGO_BUILD_TARGET": "x86_64-unknown-linux-gnu"})
    assert "/x86_64-unknown-linux-gnu/debug/" in data["exe"]
    assert not stamp(root / ".target")["eligible"]
    data, _, _ = call(extra={"CARGO_BUILD_TARGET_DIR": "configured target"})
    assert data["exe"] == str(root / "configured target/debug/stilra-dev")
    assert not call(extra={"CARGO_BUILD_TARGET_DIR": "configured target"})[1]
    assert not call(extra={"RUSTC": "/missing/compiler"}, status=101)[2].stdout
    assert not call(extra={"RUSTFLAGS": "--definitely-invalid-flag"}, status=101)[2].stdout

    timing.group("build-script-and-mutation")
    build_script = root / "tools/dev/build.rs"
    build_script.write_text('fn main() { println!("cargo:rustc-env=LAUNCHER_COMPILE_VALUE=script"); }\n')
    assert call()[0]["compile_env"] == "script"
    assert not stamp(root / ".target")["eligible"]
    assert call()[1].count("build") == 1
    build_script.unlink()
    assert call()[0]["compile_env"] == "unset"
    owner_file = root / ".target/.stilra-launchers/owners.json"
    owner_before = owner_file.read_bytes()
    stamp_file = next((root / ".target/.stilra-launchers").glob("*/dev.json"))
    stamp_before = stamp_file.read_bytes()
    mutation = {"LAUNCHER_TEST_MUTATE": str(root / "tools/dev/src/piece.rs")}
    _, commands, result = call(extra=mutation, status=1)
    assert "changed during validation" in result.stderr and commands.count("build") == 3
    assert not result.stdout and owner_file.read_bytes() == owner_before
    assert stamp_file.read_bytes() == stamp_before
    call()
    # Check cached dependency bytes before Cargo can compile them, using a private copy.
    timing.group("registry-corruption")
    registry_home = base / "registry home"
    registry_source = Path(stamp(root / ".target")["registry"][0])
    registry_name = registry_source.parent.name
    copied_source = registry_home / "registry/src" / registry_name / registry_source.name
    shutil.copytree(registry_source, copied_source)
    original_archive = registry_source.parents[2] / "cache" / registry_name / (registry_source.name + ".crate")
    copied_archive = registry_home / "registry/cache" / registry_name / original_archive.name
    copied_archive.parent.mkdir(parents=True)
    shutil.copy2(original_archive, copied_archive)
    (registry_home / "registry/index").symlink_to(registry_source.parents[2] / "index", target_is_directory=True)
    registry_env = {"CARGO_HOME": str(registry_home)}
    owner_before = owner_file.read_bytes()
    stamp_before = stamp_file.read_bytes()
    for corrupted in (copied_source / "src/lib.rs", copied_archive, copied_source / "build.rs"):
        contents = corrupted.read_bytes() if corrupted.exists() else None
        corrupted.write_bytes((contents or b"") + b"\ncorrupted fixture\n")
        _, commands, result = call(extra=registry_env, status=1)
        assert "locked regex-lite" in result.stderr and "build" not in commands
        assert not result.stdout and owner_file.read_bytes() == owner_before
        assert stamp_file.read_bytes() == stamp_before
        if contents is None:
            corrupted.unlink()
        else:
            corrupted.write_bytes(contents)
    timing.group("validation")
    review = runpy.run_path(str(source / "tools/launch/tests/fixtures/launcher_validation.py"), init_globals=timing.bindings())
    review["check"](root, base, call, stamp, environment, real_cargo)
    timing.group("compiler")
    compiler = runpy.run_path(str(source / "tools/launch/tests/fixtures/launcher_compiler.py"), init_globals=timing.bindings())
    compiler["check"](root, base, call, stamp, environment, real_cargo)
    timing.group("warm")
    warm = runpy.run_path(str(source / "tools/launch/tests/fixtures/launcher_warm.py"))
    warm["check"](root, base, call, stamp, environment)
    timing.group("shared-targets")
    second = base / "second root"
    second.mkdir()
    for name in ("tools", "libs", ".cargo", "nix"):
        shutil.copytree(root / name, second / name)
    for name in ("Cargo.toml", "Cargo.lock"):
        shutil.copy2(root / name, second / name)
    shared = {"CARGO_TARGET_DIR": str(base / "shared final"),
              "CARGO_BUILD_BUILD_DIR": str(base / "shared intermediate")}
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
    from concurrent.futures import ThreadPoolExecutor
    def concurrent(path):
        with timing.launch("dev", None, 0) as measurement:
            result = subprocess.run([str(path / "tools/scripts/dev/stilra-dev")], cwd=outside,
                                    env=environment | shared, text=True, capture_output=True)
            measurement.exit_code = result.returncode
            assert result.returncode == 0, result.stderr
            assert "manifest=" + str(path / "tools/dev") in result.stdout, result.stdout
    with ThreadPoolExecutor(max_workers=2) as pool:
        list(pool.map(concurrent, (root, second, root, second)))
    timing.group("unrelated-and-release-preservation")
    with timing.cargo(["build"]):
        subprocess.run([real_cargo, "build", "--quiet", "--locked", "-p", "fixture-unrelated"],
                       cwd=root, env=environment, check=True)
    unrelated = root / ".target/debug/fixture-unrelated"
    unrelated_before = unrelated.stat()
    with timing.cargo(["build", "--release"]):
        subprocess.run([real_cargo, "build", "--quiet", "--locked", "--release", "-p", "stilra-dev"],
                       cwd=root, env=environment, check=True)
    release = root / ".target/release/stilra-dev"
    before = release.stat()
    rewrite(root / "tools/dev/src/piece.rs", 'pub const VALUE: &str = "piece-three";\n')
    assert call()[0]["piece"] == "piece-three"
    after = release.stat()
    assert (before.st_ino, before.st_mtime_ns, before.st_ctime_ns, before.st_size) == (
        after.st_ino, after.st_mtime_ns, after.st_ctime_ns, after.st_size), "release output changed"
    assert unrelated.stat() == unrelated_before, "unrelated workspace output changed"
    timing.group("cleanup")
print("host launcher cache fixtures: passed")
PY
