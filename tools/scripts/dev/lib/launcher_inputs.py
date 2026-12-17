"""Bounded inputs for the three host tools; unknown Cargo inputs never get a fast stamp."""

import hashlib
import json
import os
import stat

VERSION = 6
REGEX = "0.1.9"
TOOLS = ("dev", "bench", "launch")


def digest(value):
    encoded = json.dumps(value, sort_keys=True, separators=(",", ":")).encode()
    return hashlib.sha256(encoded).hexdigest()


def identity(path):
    value = os.lstat(path)
    result = [
        value.st_dev,
        value.st_ino,
        value.st_mode,
        value.st_size,
        value.st_mtime_ns,
        value.st_ctime_ns,
    ]
    if stat.S_ISLNK(value.st_mode):
        result += [os.readlink(path), os.path.realpath(path)]
        try:
            target = os.stat(path)
            result += [
                target.st_dev,
                target.st_ino,
                target.st_mode,
                target.st_size,
                target.st_mtime_ns,
                target.st_ctime_ns,
            ]
        except FileNotFoundError:
            result += [None]
    return result


def read_json(path):
    try:
        with open(path) as source:
            value = json.load(source)
            return value if isinstance(value, dict) else {}
    except (OSError, ValueError):
        return {}


def valid_header(saved, root, environment):
    if saved.get("version") != VERSION or saved.get("root") != root:
        return False
    if (
        saved.get("environment") != digest(environment)
        or saved.get("eligible") is not True
        or saved.get("routes") != routes(root, environment)
    ):
        return False
    paths = (saved.get("target"), saved.get("build_directory"))
    binary = saved.get("binary")
    return (
        all(
            isinstance(path, str) and os.path.isabs(path) and "\0" not in path
            for path in paths
        )
        and isinstance(saved.get("files"), dict)
        and bool(saved["files"])
        and isinstance(saved.get("directories"), dict)
        and bool(saved["directories"])
        and isinstance(saved.get("absent"), list)
        and isinstance(binary, list)
        and len(binary) == 2
        and isinstance(binary[0], str)
        and os.path.isabs(binary[0])
        and "\0" not in binary[0]
    )


def current(saved, root, environment):
    if not valid_header(saved, root, environment):
        return False
    try:
        return (
            all(identity(path) == record[0] for path, record in saved["files"].items())
            and all(
                identity(path) == record[0] and sorted(os.listdir(path)) == record[1]
                for path, record in saved["directories"].items()
            )
            and not any(os.path.lexists(path) for path in saved["absent"])
            and identity(saved["binary"][0]) == saved["binary"][1]
        )
    except (KeyError, OSError, TypeError, AttributeError, IndexError, ValueError):
        return False


def selectors(root, environment):
    paths = []
    parent = root
    while True:
        paths += [
            os.path.join(parent, name)
            for name in (
                ".cargo/config",
                ".cargo/config.toml",
                "rust-toolchain",
                "rust-toolchain.toml",
            )
        ]
        if parent == os.path.dirname(parent):
            break
        parent = os.path.dirname(parent)
    home = environment.get("HOME", "")
    cargo_home = os.path.abspath(
        os.path.join(root, environment.get("CARGO_HOME", os.path.join(home, ".cargo")))
    )
    rustup_home = os.path.abspath(
        os.path.join(
            root, environment.get("RUSTUP_HOME", os.path.join(home, ".rustup"))
        )
    )
    paths += [os.path.join(cargo_home, name) for name in ("config", "config.toml")]
    paths += [os.path.join(rustup_home, "settings.toml")]
    for command in ("cargo", "rustc", "rustup"):
        for directory in environment.get("PATH", "").split(os.pathsep):
            path = os.path.abspath(os.path.join(root, directory, command))
            paths.append(path)
            if os.path.isfile(path) and os.access(path, os.X_OK):
                break
    return sorted(set(paths))


def selection(root, environment):
    paths = selectors(root, environment)
    return [
        routes(root, environment),
        [(path, identity(path) if os.path.lexists(path) else None) for path in paths],
    ]


class Inventory:
    def __init__(self, previous):
        self.files = {}
        self.directories = {}
        self.absent = []
        self.prior = (previous or {}).get("files", {})
        if not isinstance(self.prior, dict):
            self.prior = {}

    def file(self, path):
        if not os.path.lexists(path):
            self.absent.append(path)
            return
        value = identity(path)
        old = self.prior.get(path)
        if isinstance(old, list) and len(old) == 2 and old[0] == value:
            content = old[1]
        elif not os.path.isfile(path):
            content = None
        else:
            with open(path, "rb") as source:
                content = hashlib.file_digest(source, "sha256").hexdigest()
        self.files[path] = [value, content]

    def directory(self, path):
        if not os.path.isdir(path):
            self.absent.append(path)
            return []
        names = sorted(os.listdir(path))
        self.directories[path] = [identity(path), names]
        return names

    def tree(self, path, ancestors=()):
        resolved = os.path.realpath(path)
        if resolved in ancestors:
            raise ValueError("cyclic launcher input directory")
        for name in self.directory(path):
            child = os.path.join(path, name)
            if os.path.isdir(child):
                self.tree(child, (*ancestors, resolved))
            else:
                self.file(child)


def snapshot(root, tool, environment, compiler=None, previous=None, parts=None):
    parts = parts or {tool: "tools/" + tool, "common": "tools/common"}
    inventory = Inventory(previous)
    files, directories, absent = (
        inventory.files,
        inventory.directories,
        inventory.absent,
    )
    file, directory, tree = inventory.file, inventory.directory, inventory.tree
    local = {}
    for component, relative in parts.items():
        package = os.path.join(root, relative)
        start = set(files)
        directory(package)
        tree(os.path.join(package, "src"))
        file(os.path.join(package, "Cargo.toml"))
        file(os.path.join(package, "build.rs"))
        if component == "bench":
            file(os.path.join(root, "libs/platform/keymap/src/us-de.xkb"))
        local[component] = sorted(set(files) - start)
    for category in ("tools", "libs", "packages"):
        parent = os.path.join(root, category)
        for name in directory(parent):
            first = os.path.join(parent, name)
            if not os.path.isdir(first):
                continue
            packages = (
                [first]
                if category == "tools"
                else [
                    os.path.join(first, item)
                    for item in directory(first)
                    if os.path.isdir(os.path.join(first, item))
                ]
            )
            for component in packages:
                file(os.path.join(component, "Cargo.toml"))
    for name in (
        "Cargo.toml",
        "Cargo.lock",
        "nix/rust-toolchain.toml",
        "tools/scripts/dev/lib/launcher_cache.py",
        "tools/scripts/dev/lib/launcher_inputs.py",
        "tools/scripts/dev/lib/launcher_graph.py",
        "tools/scripts/dev/lib/launcher_artifacts.py",
    ):
        file(os.path.join(root, name))
    for path in selectors(root, environment):
        file(path)
    cargo_home = os.path.abspath(
        os.path.join(
            root,
            environment.get(
                "CARGO_HOME", os.path.join(environment.get("HOME", ""), ".cargo")
            ),
        )
    )
    registry = os.path.join(cargo_home, "registry/src")
    for name in directory(registry):
        crate = os.path.join(registry, name, "regex-lite-" + REGEX)
        if os.path.isdir(crate):
            tree(crate)
            file(
                os.path.join(
                    cargo_home, "registry/cache", name, "regex-lite-" + REGEX + ".crate"
                )
            )
    if compiler:
        for path in compiler["executables"]:
            file(path)
        tree(os.path.join(compiler["sysroot"], "lib"))
    codes = {
        name: digest(
            [
                root,
                [
                    (path, files[path][1], files[path][0][6:8])
                    for path in paths
                    if not path.endswith("/Cargo.toml")
                ],
            ]
        )
        for name, paths in local.items()
    }
    codes[tool] = digest([codes[name] for name in parts])
    return {
        "version": VERSION,
        "root": root,
        "environment": digest(environment),
        "files": files,
        "directories": directories,
        "absent": sorted(set(absent)),
        "codes": codes,
        "components": parts,
        "compiler": compiler,
        "routes": routes(root, environment),
    }


def stable(before, after):
    return all(
        before.get(key) == after.get(key)
        for key in (
            "root",
            "environment",
            "files",
            "directories",
            "absent",
            "routes",
            "compiler_key",
        )
    )


def target_hint(root, environment):
    for name in ("CARGO_TARGET_DIR", "CARGO_BUILD_TARGET_DIR"):
        if name in environment:
            return os.path.abspath(os.path.join(root, environment[name]))
    import tomllib

    try:
        with open(os.path.join(root, ".cargo/config.toml"), "rb") as source:
            target = tomllib.load(source).get("build", {}).get("target-dir", "target")
        return os.path.abspath(os.path.join(root, target))
    except (OSError, ValueError, TypeError):
        return os.path.join(root, ".target")


def routes(root, environment):
    paths = [target_hint(root, environment)]
    home = environment.get("HOME", "")
    paths += [
        environment.get(name, os.path.join(home, default))
        for name, default in (("CARGO_HOME", ".cargo"), ("RUSTUP_HOME", ".rustup"))
    ]
    if environment.get("CARGO_BUILD_BUILD_DIR"):
        paths.append(environment["CARGO_BUILD_BUILD_DIR"])
    paths += environment.get("PATH", "").split(os.pathsep)
    return [os.path.realpath(os.path.join(root, path)) for path in paths]
