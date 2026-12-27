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
