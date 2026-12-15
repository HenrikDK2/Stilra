"""Real Cargo regressions for mutable selection and unsupported local dependencies."""

import json
import subprocess
from contextlib import nullcontext

phase = globals().get("fixture_phase", lambda _label: nullcontext())
cargo_phase = globals().get("fixture_cargo", lambda _arguments: nullcontext())


def swap(base, phase, destination, contents):
    replacement = base / ("replace-" + destination.name)
    token = base / "replace-once"
    replacement.write_text(contents)
    token.touch()
    return {
        "LAUNCHER_TEST_SWAP_AFTER": phase,
        "LAUNCHER_TEST_SWAP_SOURCE": str(replacement),
        "LAUNCHER_TEST_SWAP_DESTINATION": str(destination),
        "LAUNCHER_TEST_SWAP_ONCE": str(token),
    }


def check_patch(root, base, call, stamp, environment, real_cargo):
    assert stamp(root / ".target")["registry"], "the registry must already be populated"
    patch = base / "regex-patch"
    (patch / "src").mkdir(parents=True)
    (patch / "Cargo.toml").write_text(
        '[package]\nname="regex-lite"\nversion="0.1.9"\nedition="2024"\n'
        "[features]\nstd=[]\nstring=[]\n"
    )
    (patch / "src/lib.rs").write_text(
        'pub const PATCHED: &str = "local-regex-patch";\n'
    )
    paths = [
        root / name for name in ("Cargo.toml", "Cargo.lock", "tools/common/src/lib.rs")
    ]
    original = [path.read_bytes() for path in paths]
    paths[0].write_text(
        original[0].decode()
        + f'\n[patch.crates-io]\nregex-lite = {{ path = "{patch}" }}\n'
    )
    paths[2].write_text("pub const VALUE: &str = regex_lite::PATCHED;\n")
    with cargo_phase(["generate-lockfile"]):
        subprocess.run(
            [real_cargo, "generate-lockfile", "--offline"],
            cwd=root,
            env=environment,
            check=True,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
    assert call()[0]["common"] == "local-regex-patch"
    assert not stamp(root / ".target")["eligible"]
    assert call()[1].count("build") == 1
    for path, contents in zip(paths, original, strict=True):
        path.write_bytes(contents)
    call()


def check_routes(root, base, call, stamp):
    config = root / ".cargo/config.toml"
    original = config.read_text()
    for phase in ("metadata", "build"):
        old = root / ("old-final-" + phase)
        new = root / ("new-final-" + phase)
        config.write_text(
            original.replace('target-dir = ".target"', f'target-dir = "{old}"')
        )
        call()
        owner = old / ".stilra-launchers/owners.json"
        saved = owner.read_bytes()
        state = next((old / ".stilra-launchers").glob("*/dev.json"))
        saved_state = state.read_bytes()
        replacement = original.replace(
            'target-dir = ".target"', f'target-dir = "{new}"'
        )
        extra = swap(base, phase, config, replacement)
        data, commands, _ = call(extra=extra)
        assert (
            data["exe"] == str(new / "debug/stilra-dev")
            and commands.count("metadata") >= 3
        )
        assert stamp(new)["target"] == str(new) and stamp(new)[
            "build_directory"
        ] == str(new)
        assert owner.read_bytes() == saved and state.read_bytes() == saved_state
        assert not call(extra=extra)[1]
    old = root / "old-intermediate"
    new = root / "new-intermediate"
    config.write_text(original.replace("[build]", f'[build]\nbuild-dir = "{old}"'))
    call()
    owner = old / ".stilra-launchers/owners.json"
    saved = owner.read_bytes()
    replacement = original.replace("[build]", f'[build]\nbuild-dir = "{new}"')
    _, commands, _ = call(extra=swap(base, "build", config, replacement))
    assert commands.count("metadata") >= 3 and owner.read_bytes() == saved
    assert stamp(root / ".target")["build_directory"] == str(new)
    assert not stamp(root / ".target")["eligible"]
    config.write_text(original)
    call()


def check_toolchain(root, base, call, environment):
    selected = environment.pop("RUSTUP_TOOLCHAIN", None)
    selector = root / "rust-toolchain.toml"
    contents = '[toolchain]\npath="/missing/launcher-toolchain"\n'
    try:
        # rustup proxies interpret this file; standalone Nix compilers do not.
        selector.write_text(contents)
        probes = []
        for command in ([environment["LAUNCHER_TEST_CARGO"], "-V"], ["rustc", "-Vv"]):
            span = cargo_phase(command[1:]) if command[1] == "-V" else nullcontext()
            with span as measurement:
                probe = subprocess.run(
                    command,
                    cwd=root,
                    env=environment,
                    text=True,
                    capture_output=True,
                    check=False,
                )
                if measurement is not None:
                    measurement.exit_code = probe.returncode
                probes.append(probe)
        statuses = [probe.returncode for probe in probes]
        assert all(status in (0, 1) for status in statuses), [
            (probe.returncode, probe.stderr) for probe in probes
        ]
        rejected = any(statuses)
        selector.unlink()
        baseline, _, _ = call()
        owner = root / ".target/.stilra-launchers/owners.json"
        state = next((root / ".target/.stilra-launchers").glob("*/dev.json"))
        before = owner.read_bytes(), state.read_bytes()
        extra = swap(base, "build", selector, contents)
        data, commands, result = call(extra=extra, status=int(rejected))
        assert commands.count("metadata") >= (2 if rejected else 3), commands
        assert commands.count("build") == (1 if rejected else 2), commands
        if rejected:
            assert not result.stdout
            assert before == (owner.read_bytes(), state.read_bytes())
        else:
            assert data == baseline
            assert state.read_bytes() != before[1]
            published = json.loads(state.read_text())
            assert str(selector) in published["files"]
            warm, commands, _ = call(extra=extra)
            assert warm == baseline and not commands
    finally:
        selector.unlink(missing_ok=True)
        if selected is not None:
            environment["RUSTUP_TOOLCHAIN"] = selected
    call()


def check_compiler_selection(root, base, call):
    call()
    owner = root / ".target/.stilra-launchers/owners.json"
    state = next((root / ".target/.stilra-launchers").glob("*/dev.json"))
    before = (owner.read_bytes(), state.read_bytes())
    selector = root / ".cargo/config.toml"
    original = selector.read_text()
    missing = base / "missing compiler"
    # Cargo honors this selector with both direct Nix compilers and Rustup proxies.
    extra = swap(
        base,
        "build",
        selector,
        original.replace("[build]", f"[build]\nrustc={json.dumps(str(missing))}"),
    )
    try:
        _, commands, result = call(extra=extra, status=101)
        assert str(missing) in result.stderr
        assert not result.stdout and commands.count("metadata") >= 2
        assert before == (owner.read_bytes(), state.read_bytes())
    finally:
        selector.write_text(original)
    call()


def check_corrupt_stamps(root, call):
    state = next((root / ".target/.stilra-launchers").glob("*/dev.json"))
    original = state.read_text()
    invalid = ["{", "[]"]
    for key, value in (
        ("target", []),
        ("build_directory", None),
        ("binary", []),
        ("files", {}),
        ("eligible", "invalid"),
        ("build_directory", "relative"),
    ):
        changed = json.loads(original)
        changed[key] = value
        invalid.append(json.dumps(changed))
    changed = json.loads(original)
    changed["files"][next(iter(changed["files"]))] = []
    invalid.append(json.dumps(changed))
    for contents in invalid:
        state.write_text(contents)
        _, commands, _ = call()
        assert "metadata" in commands and "build" in commands
        assert not call()[1]


def check(root, base, call, stamp, environment, real_cargo):
    with phase("validation-patch"):
        check_patch(root, base, call, stamp, environment, real_cargo)
    with phase("validation-routes"):
        check_routes(root, base, call, stamp)
    with phase("validation-compiler-selection"):
        check_toolchain(root, base, call, environment)
        check_compiler_selection(root, base, call)
    with phase("validation-corrupt-stamps"):
        check_corrupt_stamps(root, call)
