#!/usr/bin/env python3
"""Generate fixed-size Unicode filename fold records using Python's Unicode tables."""

from pathlib import Path
from unicodedata import category, normalize, unidata_version


def fold(character):
    letters = normalize("NFD", character.casefold())
    return normalize("NFC", "".join(letter for letter in letters if category(letter)[0] != "M"))


def main():
    records = bytearray()

    for scalar in range(128, 0x110000):
        character = chr(scalar)
        folded = fold(character)

        if folded != character:
            data = folded.encode()
            assert len(data) <= 12
            records.extend(scalar.to_bytes(4, "little"))
            records.extend(data.ljust(12, b"\0"))

    target = Path(__file__).parent / "src" / "filename-fold.bin"
    target.write_bytes(records)
    print(f"Unicode {unidata_version}: {len(records) // 16} records")


if __name__ == "__main__":
    main()
