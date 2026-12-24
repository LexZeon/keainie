# SPDX-License-Identifier: MIT
"""两次跑的答案逐题比（ADR 0252）：和真 Windows 任一版一样算对，打出新对、新错的题，新错的连真 Windows 的答案一起打。
用法：python3 -I diff.py <上一次的 .tsv> <这一次的> <标准答案>…
标准答案可以是文件夹（里面的 windows-20*.tsv），也可以直接给文件（刚从 CI 取回来、还没接进仓库的）；给几个都算。整卷、一份小题的输出都能比。"""
import sys
from pathlib import Path


def load(p):
    d = {}
    for line in Path(p).read_text(encoding="utf-8", errors="replace").splitlines():
        if "\t" in line:
            k, v = line.removeprefix("答 ").split("\t", 1)
            d[k] = v
    return d


def answers(paths):
    return [load(f) for p in map(Path, paths) for f in (sorted(p.glob("windows-20*.tsv")) if p.is_dir() else [p])]


if len(sys.argv) < 4:
    sys.exit(__doc__)
old, new = load(sys.argv[1]), load(sys.argv[2])
ref = answers(sys.argv[3:])
if not ref:
    sys.exit("没找到标准答案")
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
    real, now = next(r[k] for r in reversed(ref) if k in r), new.get(k, "（没答）")
    first = next((i for i, (x, y) in enumerate(zip(real, now)) if x != y), min(len(real), len(now)))
    cut = max(0, first - 60) if max(len(real), len(now)) > 150 else 0  # 长的从头一处不一样的前面一点打起
    print(f"  新错 {k}" + (f"（从第 {cut + 1} 个字起）" if cut else ""))
    for who, text in (("真的", real), ("以前", old.get(k, "（没答）")), ("现在", now)):
        print(f"    {who} {text if text == '（没答）' else text[cut : cut + 150]}")
for k in gained[:40]:
    print(f"  新对 {k}")
if len(gained) > 40:
    print(f"  ……还有 {len(gained) - 40} 道新对")
