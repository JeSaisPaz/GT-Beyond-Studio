#!/usr/bin/env python3
"""Writes crates/studio-app/src/game_letters.txt: the code points the game's menu fonts have, as hexadecimal ranges,
read from the PGF fonts of a GT Beyond checkout (runtime/fonts, made by its tools/fonts/make_pgf.py). The game writes
with ltn0 and takes what that lacks from jpn0.

    game_letters.py GT_BEYOND_CHECKOUT
"""
import struct
import sys
from pathlib import Path

OUT = Path(__file__).resolve().parents[1] / "crates/studio-app/src/game_letters.txt"


def codes(font: bytes) -> set[int]:
    """The character map follows the header and its four tables of pairs: a glyph number for each code from `first` on,
    packed from the lowest bit."""
    length, glyphs, bits = struct.unpack_from("<iii", font, 0x10)
    first = struct.unpack_from("<H", font, 0xB6)[0]
    at = struct.unpack_from("<H", font, 2)[0] + 8 * sum(font[0x102:0x106])
    packed = int.from_bytes(font[at : at + (length * bits + 31) // 32 * 4], "little")
    found = {first + i for i in range(length) if (packed >> i * bits) & ((1 << bits) - 1) < glyphs}
    assert len(found) == glyphs, f"{len(found)} codes for {glyphs} glyphs"
    return found


def main():
    fonts = Path(sys.argv[1]) / "runtime/fonts"
    ranges = []
    for code in sorted(codes((fonts / "ltn0.pgf").read_bytes()) | codes((fonts / "jpn0.pgf").read_bytes())):
        if ranges and code == ranges[-1][1] + 1:
            ranges[-1][1] = code
        else:
            ranges.append([code, code])
    words = [f"{a:x}" if a == b else f"{a:x}-{b:x}" for a, b in ranges]
    OUT.write_text("".join(" ".join(words[i : i + 12]) + "\n" for i in range(0, len(words), 12)), encoding="ascii")


if __name__ == "__main__":
    main()
