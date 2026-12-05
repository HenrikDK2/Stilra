"""Content-addressed results shared by the lint checks."""

import hashlib
import json
import os
from pathlib import Path
import shutil
import sys
import tempfile


def executable(name):
    path = shutil.which(name)

    if path is None:
        raise FileNotFoundError(name)

    resolved = Path(path).resolve()
    state = resolved.stat()

    return [str(resolved), state.st_size, state.st_mtime_ns, state.st_ctime_ns]


class LintCache:
    def __init__(self):
        self.path = Path(".target/lint/results.json")
        self.root = Path.cwd()
        self.digests = {}
        self.pending = {}
        self.original = self.load()

    def load(self):
        try:
            loaded = json.loads(self.path.read_text())
            return loaded if isinstance(loaded, dict) else {}
        except (OSError, ValueError):
            return {}

    def digest(self, path):
        path = Path(path)

        if path.is_absolute() and path.is_relative_to(self.root):
            path = path.relative_to(self.root)

        if path not in self.digests:
            self.digests[path] = hashlib.sha256(path.read_bytes()).hexdigest()

        return self.digests[path]

    def version(self, *files):
        return [
            sys.version,
            self.digest(__file__),
            *(self.digest(Path(__file__).with_name(name)) for name in files),
        ]

    def get(self, rule, key):
        encoded = json.dumps(key, sort_keys=True, separators=(",", ":"))
        digest = hashlib.sha256(encoded.encode()).hexdigest()
        # A formatter can trigger another pass before the cache is flushed.
        entry = self.pending.get(rule, self.original.get(rule))

        def remember(result):
            self.pending[rule] = [digest, result]
            return result

        if entry is not None and entry[0] == digest:
            return entry[1], remember

        return None, remember

    def per_file(self, rule, paths, version, inspect):
        return self.batch(
            rule, paths, version, lambda missing: {path: inspect(path) for path in missing}
        )

    def batch(self, rule, paths, version, inspect):
        previous, save = self.get(rule, version)
        previous = previous or {}
        digests = {str(path): self.digest(path) for path in paths}
        missing = {
            Path(name)
            for name, digest in digests.items()
            if previous.get(name, [None])[0] != digest
        }
        findings = inspect(missing) if missing else {}
        current = {
            name: [digest, findings.get(Path(name), [])]
            if Path(name) in missing
            else previous[name]
            for name, digest in digests.items()
        }

        save(current)

        return {Path(name): entry[1] for name, entry in current.items()}

    def graph(self, rule, key, inspect):
        stored, save = self.get(rule, key)
        probes = FileProbes(self)

        if stored is not None:
            facts, result = stored

            if all(probes.value(kind, path) == value for kind, path, value in facts):
                save(stored)
                return result

        result = inspect(probes)
        save([list(probes.facts.values()), result])

        return result

    def flush(self):
        if all(self.original.get(rule) == entry for rule, entry in self.pending.items()):
            return

        try:
            self.path.parent.mkdir(parents=True, exist_ok=True)

            with tempfile.NamedTemporaryFile(dir=self.path.parent, delete=False) as stream:
                temporary = Path(stream.name)

                try:
                    stream.write(json.dumps(self.load() | self.pending).encode())
                    stream.close()
                    os.replace(temporary, self.path)
                finally:
                    temporary.unlink(missing_ok=True)
        except OSError:
            pass


class FileProbes:
    """Track filesystem facts used by a cross-file rule, including ignored paths."""

    def __init__(self, cache):
        self.cache = cache
        self.facts = {}

    def value(self, kind, name):
        path = Path(name)

        if kind == "content":
            return self.cache.digest(path) if path.is_file() else None

        if kind == "resolve":
            return str(path.resolve())

        return getattr(path, kind)()

    def record(self, kind, path):
        name = str(path)
        value = self.value(kind, name)
        self.facts[kind, name] = [kind, name, value]

        return value

    def read(self, path, **kwargs):
        self.record("content", path)

        return Path(path).read_text(**kwargs)
