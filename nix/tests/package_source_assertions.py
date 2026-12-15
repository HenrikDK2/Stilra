"""Identity, default-feature and source-content assertions for Nix components."""

import json
import os
from pathlib import Path
import shutil
import subprocess

from package_source_timing import phase


EXPECTED_FAILURES = {
    "unsupported-glob",
    "unresolved-dependency",
    "missing-member-manifest",
    "missing-target-source",
}


def assert_changes(baseline, candidate, sources, derivations=None):
    for key, expected in [
        ("source", sources),
        ("derivation", sources if derivations is None else derivations),
    ]:
        actual = {name for name in baseline if baseline[name][key] != candidate[name][key]}
        assert actual == expected, f"{key}: changed {sorted(actual)}, expected {sorted(expected)}"


def check_identities(results):
    for name, result in results.items():
        assert result["success"] == (name not in EXPECTED_FAILURES), (
            f"unexpected evaluation result: {name}"
        )
    baseline = results["baseline"]["value"]["packages"]
    all_names = set(baseline)
    assert all(package["scope"]["filtered"] for package in baseline.values()), baseline
    users = lambda member: {
        name for name, package in baseline.items() if member in package["scope"]["selected"]
    }
    expected = {
        "worktree": set(),
        "leaf": {"files"},
        "shared": all_names,
        "profile": all_names,
        "lockfile": all_names,
        "lock-dependency": all_names,
        "lock-dependency-resource": all_names,
        "development-config": set(),
        "resource": {"compositor", "portal"},
        "install-data": {"files"},
        "build-script": users("libs/support/log"),
        "shader-macro": users("libs/platform/sys-vulkan"),
        "dependency": all_names,
        "dynamic-include": {"files"},
        "external-target": all_names,
        "symlink": all_names,
    }
    for name, sources in expected.items():
        assert_changes(baseline, results[name]["value"]["packages"], sources)
        print(f"source identity: {name}: {len(sources)}/{len(all_names)} components changed")
    for name in ["lockfile", "lock-dependency", "lock-dependency-resource"]:
        for package in results[name]["value"]["packages"].values():
            assert not package["scope"]["filtered"], name
            assert "unreviewed Cargo.lock dependency readers" in package["scope"]["fallback"]
    for name, contents in [
        ("lock-dependency", "first reader input\n"),
        ("lock-dependency-resource", "changed reader input\n"),
    ]:
        for package in results[name]["value"]["packages"].values():
            resource = Path(package["source"]) / "packages/panel/panel/data/source-fixture.txt"
            assert resource.read_text() == contents, (name, resource)
    assert_changes(
        results["lock-dependency"]["value"]["packages"],
        results["lock-dependency-resource"]["value"]["packages"],
        all_names,
    )
    for name in [
        "commented-include",
        "braced-include",
        "bracketed-include",
        "aliased-include",
        "commented-generic-alias",
        "commented-path",
        "conditional-path",
        "inner-path",
        "lexical-resource-edit",
    ]:
        candidate = results[name]["value"]["packages"]
        assert_changes(baseline, candidate, {"files", "panel"})
        assert not candidate["files"]["scope"]["filtered"], name
        resource = "source_fixture.rs" if name == "inner-path" else "source-fixture.txt"
        assert (
            Path(candidate["files"]["source"]) / "packages/panel/panel/data" / resource
        ).is_file(), name
    assert_changes(
        results["commented-include"]["value"]["packages"],
        results["lexical-resource-edit"]["value"]["packages"],
        {"files", "panel"},
    )
    for name in ["compiler", "flags", "revision", "release-a", "release-b"]:
        assert_changes(baseline, results[name]["value"]["packages"], set(), all_names)
    assert_changes(
        results["release-a"]["value"]["packages"],
        results["release-b"]["value"]["packages"],
        set(),
        all_names,
    )
    assert (
        "tools/common" in results["dependency"]["value"]["packages"]["files"]["scope"]["selected"]
    )
    for case, names in [
        ("build-script", expected["build-script"]),
        ("shader-macro", expected["shader-macro"]),
        ("dynamic-include", {"files"}),
        ("external-target", all_names),
        ("symlink", all_names),
    ]:
        assert all(
            not results[case]["value"]["packages"][name]["scope"]["filtered"] for name in names
        ), case
    print(
        "source identity: compiler, flags, revision, release stamping "
        "and conservative failures passed"
    )


def materialize(source, target):
    shutil.copytree(source, target, symlinks=True)
    for directory, _, files in os.walk(target):
        Path(directory).chmod(0o755)
        for name in files:
            path = Path(directory) / name
            if not path.is_symlink():
                path.chmod(path.stat().st_mode | 0o600)


def check_graphs(snapshot, temporary, run):
    with phase("graph-setup"):
        graph_root = temporary / "graphs"
        graph_root.mkdir()
        config = graph_root / ".cargo"
        config.mkdir()
        vendor = snapshot["vendor"]
        text = (Path(vendor) / ".cargo/config.toml").read_text().replace("@vendor@", vendor)
        text = text.replace('directory = "cargo-vendor-dir"', f"directory = {json.dumps(vendor)}")
        (config / "config.toml").write_text(text)
        env = dict(os.environ, CARGO_HOME=str(graph_root / "cargo-home"), RUSTC=snapshot["rustc"])
        for name in ["RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER"]:
            env.pop(name, None)
        original = graph_root / "original"
    with phase("materialize", "original"):
        materialize(snapshot["fullSource"], original)
    metadata = [
        snapshot["cargo"],
        "metadata",
        "--no-deps",
        "--format-version",
        "1",
        "--locked",
        "--offline",
    ]

    def targets(directory):
        data = json.loads(run(metadata, cwd=directory, env=env))
        return {
            package["name"]: json.dumps(package["targets"], sort_keys=True).replace(
                str(directory), "SOURCE"
            )
            for package in data["packages"]
        }

    with phase("metadata", "original"):
        original_targets = targets(original)
    for name, package in snapshot["packages"].items():
        target = graph_root / name
        with phase("materialize", name):
            materialize(package["source"], target)
        with phase("post-patch", name):
            run(["bash", "-eu", "-c", package["postPatch"]], cwd=target)
        with phase("metadata", name):
            assert targets(target) == original_targets, f"Cargo target discovery changed for {name}"
        with phase("source-bytes", name):
            for member in package["scope"]["selected"]:
                for source in (original / member).rglob("*"):
                    if source.is_file():
                        assert (
                            source.read_bytes()
                            == (target / source.relative_to(original)).read_bytes()
                        ), source
        flags = package["cargoBuildFlags"]
        command = [
            snapshot["cargo"],
            "tree",
            "--locked",
            "--offline",
            "--target",
            "x86_64-unknown-linux-gnu",
            "--edges",
            "normal,build",
            "--prefix",
            "none",
            "--format",
            "{p} features={f}",
            *flags,
        ]
        with phase("tree-original", name):
            expected = run(command, cwd=original, env=env).replace(str(original), "SOURCE")
        with phase("tree-filtered", name):
            actual = run(command, cwd=target, env=env).replace(str(target), "SOURCE")
        with phase("graph-assertions", name):
            assert actual == expected, f"Cargo feature/dependency graph changed for {name}"
        with phase("lockfile-bytes", name):
            assert (original / "Cargo.lock").read_bytes() == (target / "Cargo.lock").read_bytes()
        if name == "stilra-profile":
            with phase("poison-target", name):
                stub = target / "libs/facade/app/src/lib.rs"
                result = subprocess.run(
                    [snapshot["rustc"], "--crate-type=lib", str(stub)],
                    cwd=target,
                    text=True,
                    capture_output=True,
                    check=False,
                )
                assert (
                    result.returncode
                    and "Nix component source omitted a compiled target" in result.stderr
                )
        with phase("component-cleanup", name):
            shutil.rmtree(target)
    print(
        f"Cargo graphs: {len(snapshot['packages'])} components preserve real source "
        "and isolated default features"
    )
