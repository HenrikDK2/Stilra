"""Validate the bounded host-tool cache and execute the exact Cargo artifact."""

import importlib.util
import os
import sys
from contextlib import ExitStack, contextmanager

sys.dont_write_bytecode = True


def module(name):
    spec = importlib.util.spec_from_file_location(
        name, os.path.join(os.path.dirname(__file__), name + ".py")
    )
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


inputs = module("launcher_inputs")
graph = module("launcher_graph")
artifacts = module("launcher_artifacts")


class ChangedInputs(Exception):
    """Restart validation with newly resolved Cargo paths and compiler selection."""


def publish(path, value):
    import json
    import tempfile

    directory = os.path.dirname(path)
    os.makedirs(directory, exist_ok=True)
    descriptor, temporary = tempfile.mkstemp(prefix=".launcher-", dir=directory)
    try:
        with os.fdopen(descriptor, "w") as output:
            json.dump(value, output, separators=(",", ":"))
        os.replace(temporary, path)
    finally:
        if os.path.exists(temporary):
            os.unlink(temporary)


def run(root, environment, arguments, capture=True):
    import subprocess

    result = subprocess.run(
        arguments,
        cwd=root,
        env=environment,
        check=False,
        stdout=subprocess.PIPE if capture else sys.stderr,
        text=True,
    )
    if result.returncode:
        raise SystemExit(
            result.returncode if result.returncode > 0 else 128 - result.returncode
        )
    return result.stdout or ""


def compiler(root, environment):
    import shutil

    if not graph.default_compiler(environment, inputs.selectors(root, environment)):
        return None
    from concurrent.futures import ThreadPoolExecutor

    with ThreadPoolExecutor(3) as pool:
        queries = [
            pool.submit(run, root, environment, command)
            for command in (
                ["rustc", "-Vv"],
                ["cargo", "-V"],
                ["rustc", "--print", "sysroot"],
            )
        ]
        version, cargo_version, sysroot = (query.result() for query in queries)
    release = next(
        (line[9:] for line in version.splitlines() if line.startswith("release: ")), ""
    )
    if cargo_version.split()[1] != release:
        return None
    sysroot = sysroot.strip()
    commands = [
        shutil.which(name, path=environment.get("PATH")) for name in ("cargo", "rustc")
    ]
    commands += [os.path.join(sysroot, "bin", name) for name in ("cargo", "rustc")]
    return {
        "version": release,
        "sysroot": sysroot,
        "executables": sorted(
            {path for path in commands if path and os.path.isfile(path)}
        ),
    }


@contextmanager
def directory_lock(path):
    import fcntl

    with open(path, "a") as handle:
        fcntl.flock(handle, fcntl.LOCK_EX)
        yield handle


def lock(stack, directories):
    resolved = sorted({os.path.realpath(path) for path in directories})
    for directory in resolved:
        folder = os.path.join(directory, ".stilra-launchers")
        os.makedirs(folder, exist_ok=True)
        stack.enter_context(directory_lock(os.path.join(folder, "lock")))
    return resolved


def execute(binary, arguments):
    try:
        os.execv(binary, [binary, *arguments])
    except OSError as error:
        print(f"launcher: {binary}: {error.strerror}", file=sys.stderr)
        raise SystemExit(127 if error.errno == 2 else 126) from None


def build(root, tool, environment):
    import json

    output = run(
        root,
        environment,
        [
            "cargo",
            "build",
            "--quiet",
            "--locked",
            "-p",
            "stilra-" + tool,
            "--message-format=json-render-diagnostics",
        ],
    )
    artifacts = []
    for line in output.splitlines():
        try:
            message = json.loads(line)
        except ValueError:
            print(line, file=sys.stderr)
            continue
        if message.get("reason") == "compiler-artifact":
            artifacts.append(message)
    selected = [
        item["executable"]
        for item in artifacts
        if item["target"]["name"] == "stilra-" + tool and item.get("executable")
    ]
    if len(selected) != 1:
        raise ValueError("Cargo must select exactly one executable for this host tool")
    return selected[0], artifacts


def snapshot(root, tool, environment, compiler, previous):
    parts = graph.components(tool)
    state = inputs.snapshot(root, tool, environment, compiler, previous, parts)
    state["compiler_key"] = artifacts.compiler_key(state, inputs.digest)
    return state


def topology(root, environment):
    import json

    metadata = json.loads(
        run(
            root,
            environment,
            [
                "cargo",
                "metadata",
                "--quiet",
                "--locked",
                "--no-deps",
                "--format-version=1",
            ],
        )
    )
    if not metadata.get("build_directory"):
        raise ValueError(
            "Cargo did not report its build directory; use the pinned toolchain"
        )
    return [metadata["target_directory"], metadata["build_directory"]]


def require_selection(root, environment, selected, directories, locked):
    if (
        inputs.selection(root, environment) != selected
        or sorted({os.path.realpath(path) for path in directories}) != locked
    ):
        raise ChangedInputs


def validate(root, tool, environment, stack):
    selected = inputs.selection(root, environment)
    directories = topology(root, environment)
    target, build_dir = directories
    locked = lock(stack, directories)
    require_selection(root, environment, selected, directories, locked)
    location = os.path.join(
        target, ".stilra-launchers", inputs.digest(root), tool + ".json"
    )
    saved = inputs.read_json(location)
    if inputs.current(saved, root, environment):
        require_selection(root, environment, selected, directories, locked)
        return saved["binary"][0]
    active_compiler = compiler(root, environment)
    before = snapshot(root, tool, environment, active_compiler, saved)
    owners_path = os.path.join(build_dir, ".stilra-launchers", "owners.json")
    owners = inputs.read_json(owners_path)
    for _attempt in range(3):
        require_selection(root, environment, selected, directories, locked)
        registry = graph.verify(before)
        binary, units = build(root, tool, environment)
        after = snapshot(root, tool, environment, active_compiler, before)
        if not inputs.stable(before, after):
            raise ChangedInputs
        after["registry"] = registry
        dirty = artifacts.ownership(
            after, tool, units, owners, inputs.digest, inputs.identity
        )
        if dirty:
            if "regex-lite@0.1.9" in dirty:
                try:
                    artifacts.invalidate(
                        after,
                        units,
                        directories,
                        locked,
                        inputs.identity,
                        directory_lock,
                    )
                    dirty.remove("regex-lite@0.1.9")
                except artifacts.Unsafe:
                    # Exact deletion is unprovable (other toolchain, shared or seeded
                    # build dir): have Cargo rebuild just this crate under its own locks.
                    pass
            packages = [arg for name in dirty for arg in ("-p", name)]
            run(
                root,
                environment,
                [
                    "cargo",
                    "clean",
                    "--quiet",
                    "--locked",
                    "--profile",
                    "dev",
                    *packages,
                ],
                False,
            )
            before = after
            continue
        after.update(
            binary=[binary, inputs.identity(binary)],
            target=target,
            build_directory=build_dir,
            eligible=graph.eligible(
                after,
                tool,
                environment,
                units,
                binary,
                inputs.selectors(root, environment),
            ),
        )
        if (
            topology(root, environment) != directories
            or compiler(root, environment) != active_compiler
        ):
            raise ChangedInputs
        require_selection(root, environment, selected, directories, locked)
        checked = snapshot(root, tool, environment, active_compiler, after)
        if not inputs.stable(after, checked):
            raise ChangedInputs
        if not all(
            artifacts.artifacts_match(
                owners[inputs.digest(item["filenames"])], inputs.identity
            )
            for item in units
        ):
            raise ChangedInputs
        require_selection(root, environment, selected, directories, locked)
        publish(owners_path, owners)
        publish(location, after)
        return binary
    raise ValueError(
        "launcher inputs or artifacts changed during validation; try again"
    )


def main():
    root, package, *arguments = sys.argv[1:]
    root = os.path.realpath(root)
    tool = package.removeprefix("stilra-")
    if tool not in inputs.TOOLS:
        raise ValueError("unknown host tool")
    environment = dict(os.environ)
    environment["OLDPWD"] = environment.get("PWD", os.getcwd())
    environment["PWD"] = root
    hint = inputs.target_hint(root, environment)
    location = os.path.join(
        hint, ".stilra-launchers", inputs.digest(root), tool + ".json"
    )
    saved = inputs.read_json(location)
    if inputs.valid_header(saved, root, environment):
        with ExitStack() as stack:
            directories = [saved["target"], saved["build_directory"]]
            locked = lock(stack, directories)
            if (
                inputs.current(saved, root, environment)
                and sorted({os.path.realpath(path) for path in directories}) == locked
            ):
                execute(saved["binary"][0], arguments)
    for _attempt in range(3):
        with ExitStack() as stack:
            try:
                binary = validate(root, tool, environment, stack)
                execute(binary, arguments)
            except ChangedInputs:
                continue
    raise ValueError("launcher inputs changed during validation; try again")
    # The lock descriptors close on successful exec, after the executable is opened.


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError) as error:
        print(f"launcher: {error}", file=sys.stderr)
        raise SystemExit(1) from None
