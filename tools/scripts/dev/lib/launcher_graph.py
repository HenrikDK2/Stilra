"""Validate the supported Cargo graph and its pinned registry source bytes."""

import hashlib
import os

PIN = "1.100.1"
# Reviewed workspace libraries a tool may link, keyed by tool: name -> directory.
LIBRARIES = {
    "bench": {"score": "libs/support/score", "fixtures": "libs/support/fixtures"}
}


def components(tool):
    """Local packages whose sources build the tool, by name -> repository-relative directory."""
    return {
        tool: "tools/" + tool,
        "common": "tools/common",
        **LIBRARIES.get(tool, {}),
    }


def default_compiler(environment, selector_paths):
    import tomllib

    keys = ("RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER")
    redirected = {*keys, *("CARGO_BUILD_" + name for name in keys)}
    if any(environment.get(name) for name in redirected):
        return False
    configured = redirected | {
        "PATH",
        "HOME",
        "CARGO_HOME",
        "RUSTUP_HOME",
        "RUSTUP_TOOLCHAIN",
    }
    for path in selector_paths:
        if not path.endswith(("/config", "/config.toml")) or not os.path.isfile(path):
            continue
        with open(path, "rb") as source:
            config = tomllib.load(source)
        build = config.get("build", {})
        if (
            config.get("include")
            or any(build.get(name.lower().replace("_", "-")) for name in keys)
            or configured.intersection(config.get("env", {}))
        ):
            return False
    return True


def verify(state):
    import tarfile
    import tomllib

    try:
        with open(os.path.join(state["root"], "Cargo.lock"), "rb") as source:
            packages = tomllib.load(source).get("package", [])
    except (OSError, ValueError):
        return []
    checksum = next(
        (
            item.get("checksum")
            for item in packages
            if item["name"] == "regex-lite" and item["version"] == "0.1.9"
        ),
        None,
    )
    if not checksum:
        return []
    with open(os.path.join(state["root"], "Cargo.toml"), "rb") as source:
        workspace = tomllib.load(source)
    if workspace.get("patch") or workspace.get("replace"):
        return []
    verified = []
    for manifest in state["files"]:
        if not manifest.endswith("/regex-lite-" + "0.1.9" + "/Cargo.toml"):
            continue
        package = os.path.dirname(manifest)
        registry = os.path.dirname(package)
        archive = os.path.join(
            os.path.dirname(os.path.dirname(registry)),
            "cache",
            os.path.basename(registry),
            "regex-lite-" + "0.1.9" + ".crate",
        )
        if archive not in state["files"]:
            continue
        if not checksum or state["files"][archive][1] != checksum:
            raise ValueError("locked regex-lite archive checksum changed")
        expected = set()
        with tarfile.open(archive) as source:
            for member in source:
                if member.isdir():
                    continue
                if not member.isfile() or not member.name.startswith(
                    "regex-lite-" + "0.1.9" + "/"
                ):
                    raise ValueError("unsupported locked regex-lite archive entry")
                path = os.path.join(package, member.name.split("/", 1)[1])
                expected.add(path)
                value = hashlib.file_digest(
                    source.extractfile(member), "sha256"
                ).hexdigest()
                if state["files"].get(path, [None, None])[1] != value:
                    raise ValueError(
                        "locked regex-lite source changed; restore the Cargo registry"
                    )
        actual = {path for path in state["files"] if path.startswith(package + os.sep)}
        actual.discard(os.path.join(package, ".cargo-ok"))
        if actual != expected:
            raise ValueError(
                "locked regex-lite source membership changed; restore the Cargo registry"
            )
        verified.append(package)
    return verified


def dependencies(binary):
    with open(binary + ".d") as source:
        line = source.read().replace("\\\n", "")
    _, separator, body = line.partition(": ")
    if not separator:
        raise ValueError("unsupported Cargo dependency record")
    words, word, escaped = [], [], False
    for char in body.split("\n", 1)[0]:
        if escaped:
            word.append(char)
            escaped = False
        elif char == "\\":
            escaped = True
        elif char.isspace():
            if word:
                words.append(os.path.normpath("".join(word).replace("$$", "$")))
                word = []
        else:
            word.append(char)
    if escaped:
        raise ValueError("unsupported Cargo dependency escape")
    if word:
        words.append(os.path.normpath("".join(word).replace("$$", "$")))
    return words


def eligible(state, tool, environment, artifacts, binary, selector_paths):
    import tomllib

    root, compiler = state["root"], state["compiler"]
    allowed = {
        "CARGO_HOME",
        "CARGO_TARGET_DIR",
        "CARGO_BUILD_TARGET_DIR",
        "CARGO_BUILD_BUILD_DIR",
        "CARGO_NET_OFFLINE",
        "CARGO_TERM_COLOR",
    }
    if not compiler or compiler["version"] != PIN or not state.get("compiler_key"):
        return False
    unsupported = ("RUSTFLAGS", "RUSTC", "CARGO_ENCODED_RUSTFLAGS", "BASH_FUNC_")
    if any(
        value
        and (
            (name.startswith("CARGO_") and name not in allowed)
            or name.startswith(unsupported)
        )
        for name, value in environment.items()
    ):
        return False
    configs = [
        path
        for path in selector_paths
        if path.endswith(("/config", "/config.toml")) and os.path.exists(path)
    ]
    if configs != [os.path.join(root, ".cargo/config.toml")]:
        return False
    with open(configs[0], "rb") as source:
        config = tomllib.load(source)
    settings = config.get("build", {})
    if (
        set(config) - {"build", "env", "profile", "alias"}
        or set(settings) - {"target-dir", "rustflags"}
        or not isinstance(settings.get("target-dir"), str)
        or settings.get("rustflags") != ["-C", "force-frame-pointers=yes"]
        or config.get("env")
        != {"CLIPPY_CONF_DIR": {"value": ".cargo", "relative": True}}
        or config.get("profile") != {"flow": {"codegen-units": 32}}
    ):
        return False
    with open(os.path.join(root, "Cargo.toml"), "rb") as source:
        workspace = tomllib.load(source)
    members = set(workspace.get("workspace", {}).get("members", []))
    if (
        workspace.get("patch")
        or workspace.get("replace")
        or any(
            member not in {"packages/*/*", "libs/*/*"}
            and not member.startswith("tools/")
            and not any(member in paths.values() for paths in LIBRARIES.values())
            for member in members
        )
        or not any(member.startswith("tools/") for member in members)
    ):
        return False
    regex = {
        "version": "=0.1.9",
        "default-features": False,
        "features": ["std", "string"],
    }
    libraries = {
        name: relative
        for name, relative in state["components"].items()
        if name not in (tool, "common")
    }
    for component, relative in state["components"].items():
        package = os.path.join(root, relative)
        with open(os.path.join(package, "Cargo.toml"), "rb") as source:
            manifest = tomllib.load(source)
        library = component in libraries
        expected = (
            {}
            if component == "common" or library
            else {
                "stilra-tool-common": {"path": "../common"},
                **{
                    "stilra-" + name: {"path": os.path.relpath(path, relative)}
                    for name, path in libraries.items()
                },
            }
        )
        if component in ("dev", "common"):
            expected["regex-lite"] = regex
        # Test-only helpers: never built by `cargo build -p`, so they cannot change the artifact.
        testing = {"stilra-tool-common": {"path": "../common", "features": ["testing"]}}
        extras = ("target", "build-dependencies")
        if (
            manifest.get("dependencies", {}) != expected
            or manifest.get("dev-dependencies", {})
            != ({} if component == "common" or library else testing)
            or manifest.get("features", {})
            != ({"testing": []} if component == "common" else {})
            or any(manifest.get(name) for name in extras)
            or manifest.get("package", {}).get("build") is not None
            or os.path.exists(os.path.join(package, "build.rs"))
            or os.path.isdir(os.path.join(package, "src/bin"))
        ):
            return False
    names = {item["target"]["name"] for item in artifacts}
    expected = {"stilra-" + tool, "stilra_tool_common", "regex_lite"}
    expected |= {"stilra_" + name for name in libraries}
    if names != expected or any(
        "custom-build" in item["target"]["kind"] for item in artifacts
    ):
        return False
    registry = next(
        item["manifest_path"]
        for item in artifacts
        if item["target"]["name"] == "regex_lite"
    )
    if os.path.dirname(registry) not in state.get("registry", []):
        return False
    if not all(item["target"]["kind"] in (["bin"], ["lib"]) for item in artifacts):
        return False
    try:
        return set(dependencies(binary)).issubset(state["files"])
    except (OSError, ValueError):
        return False
