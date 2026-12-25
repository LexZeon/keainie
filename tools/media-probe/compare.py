#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# 和真 Windows 的答案逐行比：compare.py <真 Windows> <我们的> <gaps.tsv> [--keep]。info_ 开头的只看不比；_sound 结尾的是抽出来的声音
# （一格是满幅的 1/32768），每格差 1 以内算一样；gaps.tsv 里是知道不一样、还没做的：行名、差在哪、我们现在怎么答。
# 写了怎么答的，答得和真 Windows、和写着的都不一样就算退步，不然这些行弄坏了没人看见。--keep：把现在答的写进去
import sys


def rows(path):
    lines = (line.rstrip("\r\n") for line in open(path, encoding="utf-8", errors="replace"))
    return dict(line[3:].split("\t", 1) for line in lines if line.startswith("MF/") and "\t" in line)


def alike(name, a, b):
    if a == b or a is None or b is None or not name.endswith("_sound"): return a == b
    a, b = a.split(), b.split()
    if len(a) != len(b): return False
    for x, y in zip(a, b): # 只有整数那些格子能差 1，几声道、几格这些要一字不差
        if x != y and not (x.lstrip("-").isdigit() and y.lstrip("-").isdigit() and abs(int(x) - int(y)) <= 1): return False
    return a[:2] == b[:2]


real, ours = rows(sys.argv[1]), rows(sys.argv[2])
gaps = {line.split("\t")[0]: line.rstrip("\n").split("\t", 2)[1:] for line in open(sys.argv[3], encoding="utf-8") if "\t" in line and line[0] != "#"}
if "--keep" in sys.argv[4:]:
    lines = [line.rstrip("\n") for line in open(sys.argv[3], encoding="utf-8")]
    open(sys.argv[3], "w", encoding="utf-8").write("".join((line if line[:1] == "#" or "\t" not in line else "\t".join(line.split("\t")[:2] + [ours.get(line.split("\t")[0], "（没有这一行）")])) + "\n" for line in lines))
    sys.exit(0)
bad = same = 0
for name in list(real) + [name for name in ours if name not in real]:
    if name.startswith("info_"): continue
    a, b = real.get(name), ours.get(name)
    if alike(name, a, b):
        same += 1
        if name in gaps: print("%s：对了，gaps.tsv 里该划掉了" % name)
    elif name not in gaps or (gaps[name][1:] and not alike(name, gaps[name][1], b or "（没有这一行）")):
        bad += 1
        a, b = (gaps[name][1] if name in gaps else a) or "（没有这一行）", b or "（没有这一行）"
        at = max(0, next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b))) - 30)
        print("%s\n  %s …%s\n  我们       …%s" % (name, "gaps.tsv 里" if name in gaps else "真 Windows", a[at:at + 120], b[at:at + 120]))
print("%d / %d" % (same, same + bad))
sys.exit(bad != 0 or not same)
