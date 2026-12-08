"""Unpack a WOFF 1.0 font into a TrueType/OpenType file (standard library only).

    python woff_to_ttf.py in.woff out.ttf

WOFF 1.0 is the sfnt tables, each zlib-compressed, behind a small header
(https://www.w3.org/TR/WOFF/). Used for the IBM Plex Sans Arabic files that
the Zrzur web app ships (SIL OFL 1.1), so the café player draws the same type.
"""

import struct
import sys
import zlib


def unpack(data: bytes) -> bytes:
    sig, flavor, _length, num_tables = struct.unpack(">4sIIH", data[:14])
    if sig != b"wOFF":
        raise ValueError("not a WOFF 1.0 file")
    tables = []
    for i in range(num_tables):
        tag, off, comp, orig, checksum = struct.unpack(">4sIIII", data[44 + i * 20: 64 + i * 20])
        raw = data[off: off + comp]
        body = zlib.decompress(raw) if comp < orig else raw
        if len(body) != orig:
            raise ValueError(f"table {tag!r}: {len(body)} bytes, expected {orig}")
        tables.append((tag, checksum, body))
    tables.sort(key=lambda t: t[0])
    # the sfnt offset table
    pow2 = 1
    while pow2 * 2 <= num_tables:
        pow2 *= 2
    search = pow2 * 16
    out = bytearray(struct.pack(">IHHHH", flavor, num_tables, search, pow2.bit_length() - 1, num_tables * 16 - search))
    offset = 12 + 16 * num_tables
    records = bytearray()
    bodies = bytearray()
    for tag, checksum, body in tables:
        records += struct.pack(">4sIII", tag, checksum, offset + len(bodies), len(body))
        bodies += body + b"\0" * (-len(body) % 4)
    return bytes(out + records + bodies)


if __name__ == "__main__":
    with open(sys.argv[1], "rb") as f:
        ttf = unpack(f.read())
    with open(sys.argv[2], "wb") as f:
        f.write(ttf)
