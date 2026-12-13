#!/usr/bin/env python3
"""Writes the TZif fixtures of tests/time_zone.rs (R2a, DEC-721) and prints, for each, the offsets
Python's zoneinfo reads from the same bytes: the independent oracle the expected outputs of that
test were taken from. Run it from the repo root only to regenerate them; the gate never runs it.

The zone is made up, so no machine's tzdata can stand in for it: before -1e9 the local mean time
+00:09:21, then +01:00 standard, +02:00 daylight from 1e9, +01:00 again from 1.1e9, then (in the
version-2 files) the Paris rule of the footer.
"""
import io
import os
import struct
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
TYPES = [(561, 0, 0), (3600, 0, 4), (7200, 1, 8)]  # utoff, isdst, desigidx
CHARS = b"LMT\0CET\0CEST\0"
FAT = [(-1_000_000_000, 1), (1_000_000_000, 2), (1_100_000_000, 1)]
SLIM = [(-1_000_000_000, 1)]
FOOTER = b"CET-1CEST,M3.5.0,M10.5.0/3"


def block(times, tsize, types=None, extra=b""):
    types = TYPES if types is None else types
    out = io.BytesIO()
    fmt = ">l" if tsize == 4 else ">q"
    for t, _ in times:
        out.write(struct.pack(fmt, t))
    for _, i in times:
        out.write(bytes([i]))
    for utoff, isdst, idx in types:
        out.write(struct.pack(">lBB", utoff, isdst, idx))
    out.write(CHARS)
    out.write(extra)
    return out.getvalue()


def header(version, timecnt, typecnt, charcnt, isut=0):
    return b"TZif" + version + b"\0" * 15 + struct.pack(">6l", isut, 0, 0, timecnt, typecnt, charcnt)


def v1_only(times):
    return header(b"\0", len(times), len(TYPES), len(CHARS)) + block(times, 4)


def v2(times, v1_times, footer, types=None, isut=0, lead=b"\n"):
    types = TYPES if types is None else types
    extra = b"\0" * isut
    v1 = header(b"2", len(v1_times), len(types), len(CHARS), isut) + block(v1_times, 4, types, extra)
    data = header(b"2", len(times), len(types), len(CHARS), isut) + block(times, 8, types, extra)
    return v1 + data + lead + footer + b"\n"


FILES = {
    "fat.tzif": v2(FAT, FAT, FOOTER),
    "slim.tzif": v2(SLIM, [], FOOTER),
    "v1.tzif": v1_only(FAT),
    "nofooter.tzif": v2(FAT, FAT, b""),
    "truncated.tzif": v2(FAT, FAT, FOOTER)[:60],
    "badindex.tzif": v2([(-1_000_000_000, 9)], [], FOOTER),
    "badfooter.tzif": v2(FAT, FAT, b"CET-1CEST,M13.5.0,M10.5.0/3"),
    # Each breaks one rule of RFC 8536 the reader checks: an offset of 24 hours, transitions out
    # of order, a footer with no newline before it, an isutcnt that is neither 0 nor typecnt.
    "badutoff.tzif": v2(FAT, FAT, FOOTER, types=[(561, 0, 0), (86400, 0, 4), (7200, 1, 8)]),
    "unsorted.tzif": v2([(1_000_000_000, 2), (-1_000_000_000, 1)], [], FOOTER),
    # Its footer is a valid rule once its first byte is dropped, so only the newline check refuses it.
    "nonewline.tzif": v2(FAT, FAT, b"X" + FOOTER, lead=b""),
    "badcounts.tzif": v2(FAT, FAT, FOOTER, isut=1),
}

# The instants every case prints, in epoch seconds: before the first transition, each side of
# every transition, the footer's winter and summer, both 2026 Paris changes to the second, and
# the year 2100.
INSTANTS = [
    -2_000_000_000, -1_000_000_001, -1_000_000_000, 0, 999_999_999, 1_000_000_000,
    1_100_000_000, 1_200_000_000, 1_215_000_000, 1_774_745_999, 1_774_746_000,
    1_792_890_000 - 1, 1_792_890_000, 4_102_444_800,
]


def main():
    from datetime import datetime, timezone
    from zoneinfo import ZoneInfo
    for name, data in FILES.items():
        with open(os.path.join(HERE, name), "wb") as f:
            f.write(data)
    for name in ("fat.tzif", "slim.tzif", "v1.tzif", "nofooter.tzif"):
        with open(os.path.join(HERE, name), "rb") as f:
            z = ZoneInfo.from_file(f)
        print(name)
        for t in INSTANTS:
            print("  " + datetime.fromtimestamp(t, timezone.utc).astimezone(z).isoformat())
    return 0


if __name__ == "__main__":
    sys.exit(main())
