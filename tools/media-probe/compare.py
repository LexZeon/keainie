#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# 和真 Windows 的答案逐行比：compare.py <真 Windows> <我们的> <gaps.tsv>。info_ 开头的只看不比；gaps.tsv 里是知道不一样、还没做的
import sys


def rows(path):
    lines = (line.rstrip("\r\n") for line in open(path, encoding="utf-8", errors="replace"))
    return dict(line[3:].split("\t", 1) for line in lines if line.startswith("MF/") and "\t" in line)


real, ours = rows(sys.argv[1]), rows(sys.argv[2])
gaps = {line.split("\t")[0]: line.rstrip("\n").split("\t", 1)[1] for line in open(sys.argv[3], encoding="utf-8") if "\t" in line and line[0] != "#"}
bad = same = 0
for name in list(real) + [name for name in ours if name not in real]:
    if name.startswith("info_"): continue
    a, b = real.get(name), ours.get(name)
    if a == b:
        same += 1
        if name in gaps: print("%s：对了，gaps.tsv 里该划掉了" % name)
    elif name not in gaps:
        bad += 1
        a, b = a or "（没有这一行）", b or "（没有这一行）"
        at = max(0, next((i for i, (x, y) in enumerate(zip(a, b)) if x != y), min(len(a), len(b))) - 30)
        print("%s\n  真 Windows …%s\n  我们       …%s" % (name, a[at:at + 120], b[at:at + 120]))
print("%d / %d" % (same, same + bad))
sys.exit(bad != 0 or not same)
