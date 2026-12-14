# SPDX-License-Identifier: MIT
"""两次整卷逐题比（ADR 0252）：和真 Windows 任一版一样算对，打出新对、新错的题。
用法：python3 -I diff.py <上一轮的 whole.tsv> <这一轮的> <标准答案文件夹（windows-2022.tsv、windows-2025.tsv）>"""
import sys
from pathlib import Path


def load(p):
    d = {}
    for line in Path(p).read_text(encoding="utf-8", errors="replace").splitlines():
        if "\t" in line:
            k, v = line.split("\t", 1)
            d[k] = v
    return d


old, new = load(sys.argv[1]), load(sys.argv[2])
ref = [load(f) for f in sorted(Path(sys.argv[3]).glob("windows-20*.tsv"))]
right = lambda d, k: any(r.get(k) == d.get(k) for r in ref if k in r)
gained, lost = [], []
for k in sorted(set(old) | set(new)):
    if not any(k in r for r in ref):
        continue
    a, b = right(old, k), right(new, k)
    if a != b:
        (gained if b else lost).append(k)
print(f"新对 {len(gained)} 道，新错 {len(lost)} 道")
for k in lost:
    print(f"  新错 {k}\n    以前 {old.get(k, '（没答）')[:150]}\n    现在 {new.get(k, '（没答）')[:150]}")
for k in gained[:40]:
    print(f"  新对 {k}")
if len(gained) > 40:
    print(f"  ……还有 {len(gained) - 40} 道新对")
