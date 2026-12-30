# SPDX-License-Identifier: MIT
"""d2d.sh 用的打分：对上几行、一共几行，对不上的写进文件。
用法：d2dscore.py <题名> <真 Windows> <我们> <差异写到哪>"""
import gzip
import importlib.util
from pathlib import Path
import sys

name, real, ours, out = sys.argv[1:5]
here = Path(__file__).resolve().parent


def load(module):
    spec = importlib.util.spec_from_file_location(module, here / (module + '.py'))
    found = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(found)
    return found


def text(path):
    data = Path(path).read_bytes()
    return (gzip.decompress(data) if data[:2] == b'\x1f\x8b' else data).decode('utf-8-sig').splitlines()


def answers(path):
    lines = text(path)
    if not name.startswith('d2dnest'):
        return [line for line in lines if line != 'END']
    # d2dnest 的同名调用有多次。按出现次序逐一比原值，最后一行还须是 END。
    seen = {}
    rows = []
    for i, line in enumerate(lines):
        key, _, value = line.partition('\t')
        seen[key] = seen.get(key, 0) + 1
        if line == 'END' and i != len(lines) - 1:
            value = '提前结束'
        rows.append(f'{key}#{seen[key]}\t{value}')
    return rows


a, b = map(answers, (real, ours))


def same(x, y):
    return x == y


if name in ('d2dgrad', 'd2ddash'):
    same = load('d2dgrad').near
elif name == 'd2dcolor2':
    import math
    import struct

    # d2dcolor2 的同一点会遇到八位半格取整和硬件线性过滤权重的末位差。
    # 沿用长题的每道一格，半浮点按 1/255 向上取到 .004，越界按相对差。
    # Map 以前的返回码、Unmap 和没有像素的行仍逐字比。
    def same(x, y):
        if x == y:
            return True
        a, b = x.split(), y.split()
        if 'map=00000000' not in a:
            return False
        start = a.index('map=00000000') + 1
        if len(a) != start + 17 or len(a) != len(b) or a[:start] != b[:start] or a[-1] != b[-1]:
            return False
        try:
            for left, right in zip(a[start:-1], b[start:-1]):
                if len(left) != len(right) or len(left) not in (8, 16):
                    return False
                if len(left) == 8:
                    if any(abs(u - v) > 1 for u, v in zip(bytes.fromhex(left), bytes.fromhex(right))):
                        return False
                else:
                    for u, v in zip(struct.unpack('>4e', bytes.fromhex(left)), struct.unpack('>4e', bytes.fromhex(right))):
                        if u == v or (math.isnan(u) and math.isnan(v)):
                            continue
                        if not abs(u - v) <= .004 * max(1, abs(u)):
                            return False
        except (ValueError, struct.error):
            return False
        return True
elif name in ('d2dblur', 'd2dtune', 'd2dtune2', 'd2dtune3'):
    import math
    import struct

    # 逐点的半精度位串，最前面可以有这一串从第几格起。显卡线性取样的权重只有八位，
    # 一条响应按 .004，逐点按 .01，大于一的按相对差。外框和返回码逐字比。
    def same(x, y):
        if x == y:
            return True
        (key, a), (other, b) = x.split('\t'), (y or '\t').split('\t')
        curve = key.split('/')[0] in ('line', 'hard') or key.endswith('/line')
        if key != other or not (curve or '/row' in key):
            return False
        room = .004 if curve else .01
        rows = []
        for text in (a, b):
            start, bits = text.split(' ', 1) if curve and ' ' in text else (0, text)
            bits = bytes.fromhex(bits)
            rows.append({int(start) + i: v[0] for i, v in enumerate(struct.iter_unpack('>e', bits))})
        return all(u == v or (math.isnan(u) and math.isnan(v)) or abs(u - v) <= room * max(1, abs(u))
                   for u, v in ((rows[0].get(i, 0), rows[1].get(i, 0)) for i in rows[0].keys() | rows[1].keys()))
elif name == 'd2daa':
    # 覆盖率 32/64 正好是 127.5：真 Windows 那台取 80，苹果的显卡取 7f。每个点只放过差 1
    def same(x, y):
        (key, p), (other, q) = x.split('\t'), y.split('\t')
        return key == other and len(p) == len(q) and all(
            abs(int(p[i:i + 2], 16) - int(q[i:i + 2], 16)) <= 1 for i in range(0, len(p), 2))
elif name.startswith('d2dgeom'):
    compare = load('d2dgeom').compare

    def same(x, y):
        key, *ref = x.split('\t')
        try:
            return x == y or not compare(key, ref, y.split('\t')[1:])
        except (ValueError, IndexError):
            return False
if all('\t' in line for line in a):
    left, right = ({}, {})
    for lines, rows in ((a, left), (b, right)):
        for line in lines:
            key, _, value = line.partition('\t')
            rows[key] = value
    pairs = [(f'{k}\t{v}', f'{k}\t{right[k]}' if k in right else None) for k, v in left.items()]
else:
    pairs = [(line, b[i] if i < len(b) else None) for i, line in enumerate(a)]
wrong = [(x, y) for x, y in pairs if y is None or not same(x, y)]
Path(out).write_text(''.join(f'真 {x}\n我 {y}\n' for x, y in wrong), encoding='utf-8')
print(len(pairs) - len(wrong), len(pairs))
