#!/usr/bin/env python3
"""Print the game's map id table: map id, region folder and map name.

The exe holds a table at VA 0x1EE23A0 of 24-byte entries, one per map id:
pointers to the map's .ebp, .mot and .fpk paths (us language), or zeros for
an unused id. The id is the one in save record +0x1244 (analysis/formats/save.md).

usage: map_ids.py <FFXII_TZA.exe>   (prints TSV: id, region, map, ebp path)
"""
import struct
import sys

TABLE = 0x1EE23A0
MAX_IDS = 0x600


def main():
    b = open(sys.argv[1], 'rb').read()
    pe = struct.unpack_from('<I', b, 0x3C)[0]
    ns = struct.unpack_from('<H', b, pe + 6)[0]
    so = struct.unpack_from('<H', b, pe + 20)[0]
    base = struct.unpack_from('<Q', b, pe + 24 + 24)[0]
    secs = []
    for i in range(ns):
        o = pe + 24 + so + 40 * i
        vs, va, rs, ra = struct.unpack_from('<IIII', b, o + 8)
        secs.append((base + va, rs, ra))

    def v2f(v):
        for va, rs, ra in secs:
            if va <= v < va + rs:
                return v - va + ra
        return None

    def cstr(v):
        o = v2f(v)
        if o is None:
            return None
        return b[o:b.find(b'\0', o)].decode('latin1')

    print('id\tregion\tmap\tebp')
    for i in range(MAX_IDS):
        o = v2f(TABLE + i * 24)
        if o is None:
            break
        p = struct.unpack_from('<Q', b, o)[0]
        if not p:
            continue
        path = cstr(p)
        if not path or 'plan_map' not in path:
            continue
        parts = path.replace('\\', '/').split('/')
        k = parts.index('plan_map')
        print(f'0x{i:03X}\t{parts[k + 1]}\t{parts[k + 2]}\t{path}')


if __name__ == '__main__':
    main()
