# SPDX-License-Identifier: MIT
"""列出整卷里某个前缀下没对的题：底座的答案和真 Windows 的（2022 一行，2025 不一样再一行），逐个字段标出不一样的（ADR 0252）。
用法：python3 -I wrong.py <whole.tsv> <标准答案文件夹> <题名前缀> [最多几道]"""
import sys
from pathlib import Path


def load(p):
    d = {}
    for line in Path(p).read_text(encoding="utf-8", errors="replace").splitlines():
        if "\t" in line:
            k, v = line.split("\t", 1)
            d[k] = v
    return d


base = load(sys.argv[1])
refs = {f.stem: load(f) for f in sorted(Path(sys.argv[2]).glob("windows-20*.tsv"))}
prefix, most = sys.argv[3], int(sys.argv[4]) if len(sys.argv) > 4 else 40
names = sorted({k for r in refs.values() for k in r if k.startswith(prefix)})
wrong = [k for k in names if not any(r.get(k) == base.get(k) for r in refs.values())]
print(f"{prefix}：{len(names)} 道，没对 {len(wrong)} 道")
for k in wrong[:most]:
    got = base.get(k, "（没答）")
    print(f"- {k}")
    print(f"    底座  {got}")
    shown = set()
    for version, r in refs.items():
        want = r.get(k)
        if want is None or want in shown:
            continue
        shown.add(want)
        a, b = got.split(" "), want.split(" ")
        marks = [y for x, y in zip(a, b) if x != y] + b[len(a):]
        print(f"    {version[-4:]}  {want}")
        print(f"          不一样：{' '.join(marks)[:200]}")
