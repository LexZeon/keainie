#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""把 Direct2D 常用的着色器事先编好，写成 dlls/d2d1/baked.h。

以前每个用 Direct2D 的程序一开，都要把同样几份着色器现编一遍，一百来毫秒。编译器就是我们自己那份，
在哪编都一样，所以先编好带着。钥匙是源码的哈希：源码改了没重新生成，只是回到现编，不会用错。

先把 baked.h 清空（--empty），编库，用它画一遍并留下日志，再从日志生成：
  tools/d2dbake/bake.py --empty dlls/d2d1/baked.h
  WINEDEBUG=-all,trace+d2dbake <跑 cost.cpp 编出来的程序> 2> bake.txt
  tools/d2dbake/bake.py bake.txt dlls/d2d1/baked.h
生成以后再跑一遍，日志里不该再有这几份的 bake 行。
"""
import re
import struct
import sys

NAMES = ('outline', 'bezier_outline', 'arc_outline', 'triangle', 'curve', 'coverage', 'paint')


def squeeze(data):
    """LZNT1：四千字节一段，系统自带的 RtlDecompressBuffer 能解。"""
    out = bytearray()
    for at in range(0, len(data), 4096):
        chunk, seen, pos, packed = data[at:at + 4096], {}, 0, bytearray()
        while pos < len(chunk):
            flags, group = 0, bytearray()
            for bit in range(8):
                if pos >= len(chunk):
                    break
                shift = 12
                while pos > 16 and (pos - 1) >> (16 - shift):
                    shift -= 1
                limit, best, where = min((1 << shift) - 1 + 3, len(chunk) - pos), 0, 0
                for back in reversed(seen.get(chunk[pos:pos + 3], ())):
                    size = 3
                    while size < limit and chunk[back + size] == chunk[pos + size]:
                        size += 1
                    if size > best and size <= limit:
                        best, where = size, pos - back
                step = best if best >= 3 else 1
                if step > 1:
                    flags |= 1 << bit
                    group += struct.pack('<H', (where - 1) << shift | (best - 3))
                else:
                    group.append(chunk[pos])
                for i in range(pos, pos + step):
                    seen.setdefault(chunk[i:i + 3], []).append(i)
                pos += step
            packed.append(flags)
            packed += group
        if len(packed) < len(chunk):
            out += struct.pack('<H', 0xb000 | (len(packed) - 1)) + packed
        else:
            out += struct.pack('<H', 0x3000 | (len(chunk) - 1)) + chunk
    return bytes(out)


def read(path):
    codes = {}
    for line in open(path, encoding='latin-1'):
        m = re.search(r'bake ([0-9a-f]+) (\w+) (\d+) (\d+) ([0-9a-f]+)', line)
        if not m or m[2] not in NAMES:
            continue
        key, size, at = int(m[1], 16), int(m[3]), int(m[4])
        codes.setdefault(key, (m[2], bytearray(size)))[1][at:at + len(m[5]) // 2] = bytes.fromhex(m[5])
    return codes


def main():
    log, target = sys.argv[1:]
    codes = {} if log == '--empty' else read(log)
    lines = ['/* 由 tools/d2dbake/bake.py 生成，别手改。源码在 device.c。 */', '']
    table = []
    for i, (key, (name, code)) in enumerate(sorted(codes.items(), key=lambda c: (NAMES.index(c[1][0]), c[0]))):
        packed = squeeze(bytes(code))
        words = struct.unpack('<%dQ' % ((len(packed) + 7) // 8), packed.ljust((len(packed) + 7) // 8 * 8, b'\0'))
        lines += [f'static const ULONGLONG baked_{i}[] = /* {name} */', '{']
        lines += ['    ' + ' '.join('0x%016x,' % w for w in words[j:j + 5]) for j in range(0, len(words), 5)]
        lines += ['};', '']
        table.append(f'    {{0x{key:016x}, baked_{i}, {len(packed)}, {len(code)}}},')
        print(name, len(code), '->', len(packed))
    lines += ['static const struct { ULONGLONG key; const ULONGLONG *data; ULONG packed, size; } baked[] =', '{',
              *(table or ['    {0}']), '};']
    open(target, 'w', encoding='utf-8').write('\n'.join(lines) + '\n')


main()
