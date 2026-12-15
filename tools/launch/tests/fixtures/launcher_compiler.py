"""A same-version compiler change must rebuild related units and reject opaque reuse."""

import json
import os
import runpy
import shutil
import subprocess
from contextlib import nullcontext
from pathlib import Path

phase = globals().get("fixture_phase", lambda _label: nullcontext())
cargo_phase = globals().get("fixture_cargo", lambda _arguments: nullcontext())


def cargo(root, environment, arguments):
    with cargo_phase(arguments):
        child = subprocess.run(
            [environment["LAUNCHER_TEST_CARGO"], *arguments],
            cwd=root,
            env=environment,
            text=True,
            capture_output=True,
            check=False,
        )
        try:
            child.check_returncode()
        except subprocess.CalledProcessError as error:
            error.add_note(child.stderr)
            raise
        return [
            value
            for line in child.stdout.splitlines()
            if (value := json.loads(line)).get("reason") == "compiler-artifact"
        ]


def identity(path):
    value = Path(path).stat()
    return [
        value.st_dev,
        value.st_ino,
        value.st_mode,
        value.st_size,
        value.st_mtime_ns,
        value.st_ctime_ns,
    ]


def install(proxy, version, times=None):
    candidate = proxy / "rustc-next"
    shutil.copy2(
        Path(__file__).with_name("launcher-rustc-" + version + ".sh"), candidate
    )
    if times:
        os.utime(candidate, ns=(times.st_atime_ns, times.st_mtime_ns))
    candidate.replace(proxy / "rustc")


def prepare(root, environment):
    paths = [
        root / name
        for name in (
            "Cargo.toml",
            "Cargo.lock",
            "tools/dev/src/main.rs",
            "tools/unrelated/Cargo.toml",
        )
    ]
    original = {path: path.read_bytes() for path in paths}
    paths[2].write_text(
        original[paths[2]]
        .decode()
        .replace(
            "fn main() {",
            'fn main() {\nprintln!("compiler={}", '
            'if cfg!(launcher_compiler_changed) { "new" } else { "old" });',
            1,
        )
    )
    legacy = root / "tools/regex-old"
    (legacy / "src").mkdir(parents=True)
    (legacy / "Cargo.toml").write_text(
        '[package]\nname="regex-lite"\nversion="0.1.8"\n'
        'edition="2024"\n[lints]\nworkspace=true\n'
    )
    (legacy / "src/lib.rs").write_text("pub const LEGACY: usize = 8;\n")
    paths[3].write_text(
        original[paths[3]].decode() + "\n[dependencies]\n"
        'regex-old = { package="regex-lite", path="../regex-old" }\n'
    )
    cargo(root, environment, ["generate-lockfile", "--quiet", "--offline"])
    common = ["build", "--quiet", "--locked", "--message-format=json", "-p"]
    artifacts = cargo(root, environment, [*common, "fixture-unrelated"])
    artifacts += cargo(root, environment, [*common, "stilra-dev", "--release"])
    protected = {
        path: identity(path) for item in artifacts for path in item["filenames"]
    }
    return original, protected


def opaque(root, base, call, environment, settings, proxy):
    manifest, lock = root / "Cargo.toml", root / "Cargo.lock"
    original = manifest.read_bytes(), lock.read_bytes()
    patch = base / "compiler-opaque"
    target = base / "opaque target"
    settings = settings | {"CARGO_TARGET_DIR": str(target)}
    (patch / "src").mkdir(parents=True)
    (patch / "Cargo.toml").write_text(
        '[package]\nname="regex-lite"\nversion="0.1.9"\n'
        'edition="2024"\n[features]\nstd=[]\nstring=[]\n'
    )
    (patch / "src/lib.rs").write_text("pub const OPAQUE: usize = 9;\n")
    manifest.write_text(
        original[0].decode() + f'\n[patch.crates-io]\nregex-lite={{path="{patch}"}}\n'
    )
    cargo(root, environment | settings, ["generate-lockfile", "--quiet", "--offline"])
    assert call(extra=settings)[0]["compiler"] == "new"
    owner = target / ".stilra-launchers/owners.json"
    state = next((target / ".stilra-launchers").glob("*/dev.json"))
    before = owner.read_bytes(), state.read_bytes()
    install(proxy, "v1", (proxy / "rustc").stat())
    _, commands, result = call(extra=settings, status=1)
    assert "unsupported dependency" in result.stderr and not result.stdout
    assert str(patch / "Cargo.toml") in result.stderr
    assert "clean that dependency's development artifacts" in result.stderr
    assert "clean" not in commands and before == (
        owner.read_bytes(),
        state.read_bytes(),
    )
    cargo(
        root,
        environment | settings,
        ["clean", "--quiet", "--locked", "--profile", "dev", "-p", "regex-lite@0.1.9"],
    )
    assert call(extra=settings)[0]["compiler"] == "old"
    assert not json.loads(state.read_text())["eligible"]
    assert "clean" not in call(extra=settings)[1]
    manifest.write_bytes(original[0])
    lock.write_bytes(original[1])


def redirected(root, base, call, stamp, environment, settings):
    proxy = base / "compiler-proxy"
    config = root / ".cargo/config.toml"
    original = config.read_text()
    try:
        for mode in ("environment", "config"):
            target = base / ("redirected " + mode)
            options = settings | {
                "PATH": environment["PATH"],
                "CARGO_TARGET_DIR": str(target),
            }
            if mode == "environment":
                options["RUSTC"] = str(proxy / "rustc")
            else:
                config.write_text(
                    original.replace("[build]", f'[build]\nrustc="{proxy / "rustc"}"')
                )
            install(proxy, "v1", (proxy / "rustc").stat())
            assert call(extra=options)[0]["compiler"] == "old"
            saved = stamp(target)
            assert saved["compiler"] is None and saved["compiler_key"] is None
            assert not saved["eligible"]
            owner = target / ".stilra-launchers/owners.json"
            ready = next((target / ".stilra-launchers").glob("*/dev.json"))
            before = owner.read_bytes(), ready.read_bytes()
            assert all(
                value["compiler"] is None for value in json.loads(before[0]).values()
            )
            install(proxy, "v2", (proxy / "rustc").stat())
            _, commands, result = call(extra=options, status=1)
            assert "redirected or unidentified compiler" in result.stderr
            assert not result.stdout and "clean" not in commands
            assert before == (owner.read_bytes(), ready.read_bytes())
    finally:
        config.write_text(original)


def check(root, base, call, stamp, environment, _real_cargo):
    proxy = base / "compiler-proxy"
    proxy.mkdir()
    log = base / "compiler-invocations"
    settings = {
        "PATH": str(proxy) + os.pathsep + environment["PATH"],
        "LAUNCHER_TEST_RUSTC": shutil.which("rustc", path=environment["PATH"]),
        "LAUNCHER_TEST_RUSTC_LOG": str(log),
    }
    install(proxy, "v1")
    with phase("compiler-prepare"):
        original, protected = prepare(root, environment | settings)
    try:
        with phase("compiler-replacement"):
            assert call(extra=settings)[0]["compiler"] == "old"
            old_key = stamp(root / ".target")["compiler_key"]
            query = [str(proxy / "rustc"), "-Vv"]
            version = subprocess.run(
                query,
                env=environment | settings,
                text=True,
                capture_output=True,
                check=True,
            ).stdout
            install(proxy, "v2", (proxy / "rustc").stat())
            assert (
                subprocess.run(
                    query,
                    env=environment | settings,
                    text=True,
                    capture_output=True,
                    check=True,
                ).stdout
                == version
            )
            log.write_text("")
            data, commands, _ = call(extra=settings)
            assert data["compiler"] == "new" and commands.count("clean") == 1
            assert commands.count("build") == 2
            assert {"regex_lite", "stilra_tool_common", "stilra_dev"}.issubset(
                log.read_text().splitlines()
            )
            assert stamp(root / ".target")["compiler_key"] != old_key
            assert stamp(root / ".target")["eligible"]
            log.write_text("")
            assert not call(extra=settings)[1] and not log.read_text()
            assert all(identity(path) == record for path, record in protected.items())
        with phase("compiler-native"):
            native = runpy.run_path(str(Path(__file__).with_name("launcher_native.py")))
            native["check"](
                root,
                base,
                call,
                stamp,
                environment,
                {
                    "install": install,
                    "cargo": cargo,
                    "identity": identity,
                    "real_rustc": settings["LAUNCHER_TEST_RUSTC"],
                },
            )
        with phase("compiler-opaque"):
            opaque(root, base, call, environment, settings, proxy)
        assert all(identity(path) == record for path, record in protected.items())
        with phase("compiler-redirected"):
            redirected(root, base, call, stamp, environment, settings)
    finally:
        for path, contents in original.items():
            path.write_bytes(contents)
        shutil.rmtree(root / "tools/regex-old")
    call()
