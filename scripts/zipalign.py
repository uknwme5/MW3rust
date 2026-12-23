#!/usr/bin/env python3
"""Dependency-free `zipalign` for LUDOrust APKs.

Usage:
    zipalign.py SRC.apk DST.apk [ABI=PATH_TO_SO ...] [--verify-only APK]

Rewrites an APK zip so that every uncompressed entry starts on a suitable
boundary: shared libraries (`.so`) on a 16 KB boundary (for Android 15+ 16 KB
page devices), everything else on a 4-byte boundary. Optional `ABI=PATH`
arguments add `lib/<ABI>/<basename>` entries (stored, page aligned).

Only stored (uncompressed) entries need alignment, and `resources.arsc` plus
native libraries are kept stored. All other entries keep their original
compression method.
"""

from __future__ import annotations

import struct
import sys
import zlib
from pathlib import Path

SO_ALIGN = 16384
DEFAULT_ALIGN = 4
ALIGN_EXTRAS = {".so": SO_ALIGN}
FORCE_STORED = {"resources.arsc"}


def align_for(name: str) -> int:
    for suffix, align in ALIGN_EXTRAS.items():
        if name.endswith(suffix):
            return align
    return DEFAULT_ALIGN


def read_entries(src: Path):
    """Return [(name, method, date_time, data)] from an existing zip/apk."""
    raw = src.read_bytes()
    entries = []
    eocd = raw.rfind(b"PK\x05\x06")
    if eocd < 0:
        raise SystemExit(f"{src}: not a zip file (no end-of-central-directory)")
    (_, disk, cd_disk, n_disk, n_total, cd_size, cd_off, _) = struct.unpack_from("<IHHHHIIH", raw, eocd)
    if disk != 0 or cd_disk != 0 or n_disk != n_total:
        raise SystemExit(f"{src}: multi-disk archives are not supported")
    pos = cd_off
    for _ in range(n_total):
        sig, ver_made, ver_need, flags, method, mtime, mdate, crc, csize, usize, nlen, elen, clen, dstart, iattr, eattr, lho = struct.unpack_from(
            "<IHHHHHHIIIHHHHHII", raw, pos
        )
        if sig != 0x02014B50:
            raise SystemExit(f"{src}: corrupt central directory")
        name = raw[pos + 46 : pos + 46 + nlen].decode("utf-8")
        pos += 46 + nlen + elen + clen
        lsig, lver, lflags, lmethod, lmtime, lmdate, lcrc, lcsize, lusize, lnlen, lelen = struct.unpack_from(
            "<IHHHHHIIIHH", raw, lho
        )
        if lsig != 0x04034B50:
            raise SystemExit(f"{src}: corrupt local header for {name}")
        data_off = lho + 30 + lnlen + lelen
        comp = raw[data_off : data_off + csize]
        if method == 8:
            data = zlib.decompress(comp, -15)
        elif method == 0:
            data = comp
        else:
            raise SystemExit(f"{src}: unsupported compression method {method} for {name}")
        if len(data) != usize or (zlib.crc32(data) & 0xFFFFFFFF) != crc:
            raise SystemExit(f"{src}: CRC/size mismatch for {name}")
        entries.append((name, method, (mdate, mtime), data))
    return entries


def dos_datetime():
    # 2026-01-01 00:00:00 in MS-DOS format, so builds are reproducible.
    return (0x0021, 0x0000)


def write_apk(dst: Path, entries):
    out = bytearray()
    central = bytearray()
    for name, orig_method, _dt, data in entries:
        name_b = name.encode("utf-8")
        flags = 0x0800 if any(b > 0x7F for b in name_b) else 0
        crc = zlib.crc32(data) & 0xFFFFFFFF
        if name.endswith("/"):
            method = 0
            payload = b""
        elif name.endswith(tuple(ALIGN_EXTRAS)) or name in FORCE_STORED:
            method = 0
            payload = data
        elif orig_method == 0:
            method = 0
            payload = data
        else:
            method = 8
            comp = zlib.compressobj(9, zlib.DEFLATED, -15)
            payload = comp.compress(data) + comp.flush()

        extra = b""
        if method == 0 and not name.endswith("/"):
            align = align_for(name)
            base = len(out) + 30 + len(name_b)
            pad = (align - base % align) % align
            if pad:
                if pad < 4:
                    pad += align
                # Android ZIP alignment extra field (header id 0xD935).
                extra = struct.pack("<HH", 0xD935, pad - 4) + b"\0" * (pad - 4)

        mdate, mtime = dos_datetime()
        version = 20
        lho = len(out)
        out += struct.pack(
            "<IHHHHHIIIHH",
            0x04034B50, version, flags, method, mtime, mdate,
            crc, len(payload), len(data), len(name_b), len(extra),
        )
        out += name_b + extra + payload
        central += struct.pack(
            "<IHHHHHHIIIHHHHHII",
            0x02014B50, (3 << 8) | version, version, flags, method, mtime, mdate,
            crc, len(payload), len(data), len(name_b), len(extra), 0, 0, 0, 0, lho,
        )
        central += name_b + extra

    cd_off = len(out)
    out += central
    out += struct.pack(
        "<IHHHHIIH", 0x06054B50, 0, 0, len(entries), len(entries), len(central), cd_off, 0
    )
    dst.parent.mkdir(parents=True, exist_ok=True)
    dst.write_bytes(bytes(out))


def verify(apk: Path) -> bool:
    raw = apk.read_bytes()
    eocd = raw.rfind(b"PK\x05\x06")
    (_, _, _, _, n_total, _, cd_off, _) = struct.unpack_from("<IHHHHIIH", raw, eocd)
    pos = cd_off
    ok = True
    for _ in range(n_total):
        (sig, _, _, _, method, _, _, _, csize, usize, nlen, elen, clen, _, _, _, lho) = struct.unpack_from(
            "<IHHHHHHIIIHHHHHII", raw, pos
        )
        name = raw[pos + 46 : pos + 46 + nlen].decode("utf-8")
        pos += 46 + nlen + elen + clen
        _, _, _, _, _, _, _, _, _, lnlen, lelen = struct.unpack_from("<IHHHHHIIIHH", raw, lho)
        data_off = lho + 30 + lnlen + lelen
        need = align_for(name) if method == 0 else 1
        good = data_off % need == 0
        ok = ok and good
        if name.endswith(".so") or name.endswith(".arsc") or not good:
            print(f"  {'OK ' if good else 'BAD'} {name:<44} method={method} offset={data_off} align={need} size={usize}")
    return ok


def main(argv):
    if len(argv) >= 3 and argv[1] == "--verify-only":
        return 0 if verify(Path(argv[2])) else 1
    if len(argv) < 3:
        raise SystemExit(__doc__)
    src, dst = Path(argv[1]), Path(argv[2])
    entries = read_entries(src)
    names = {e[0] for e in entries}
    added = []
    for spec in argv[3:]:
        abi, _, path = spec.partition("=")
        so = Path(path)
        if not abi or not so.is_file():
            raise SystemExit(f"bad --add-lib argument: {spec}")
        entry = f"lib/{abi}/{so.name}"
        if entry in names:
            raise SystemExit(f"{entry} is already present in {src}")
        added.append((entry, 0, None, so.read_bytes()))
    # Native libraries go right after resources.arsc so page-aligned blocks are adjacent.
    insert_at = 0
    for i, (name, *_rest) in enumerate(entries):
        if name == "resources.arsc":
            insert_at = i + 1
    entries = entries[:insert_at] + added + entries[insert_at:]
    write_apk(dst, entries)
    print(f"aligned {dst} ({dst.stat().st_size} bytes)")
    return 0 if verify(dst) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv))
