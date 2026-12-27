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


a, b = ([line for line in text(p) if line != 'END'] for p in (real, ours))


def same(x, y):
    return x == y


if name in ('d2dgrad', 'd2ddash'):
    same = load('d2dgrad').near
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
