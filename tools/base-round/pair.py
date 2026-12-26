# SPDX-License-Identifier: MIT
"""改之前、改之后两个底座交替成对跑 bench.exe，比每一轮的比值（ADR 0252，从攻坚手册里的做法搬来）。
用法：python3 -I pair.py <改之前的 keainie-base> <改之后的> <ntdll.dll> <bench.exe> <轮数> <名字,名字>"""
import os
import statistics
import subprocess
import sys
import tempfile

old, new, ntdll, bench, rounds, names = sys.argv[1:7]
names = names.split(",")
bins = {"old": old, "new": new}
vals = {k: {n: [] for n in names} for k in bins}
# 两边各一个用完就删的家：不写进默认的 ~/.keainie/base，也不轮流把对方的登记项种子作废
room = tempfile.TemporaryDirectory()
homes = {k: dict(os.environ, KEAINIE_HOME=os.path.join(room.name, k)) for k in bins}
for r in range(int(rounds)):
    for k in (["old", "new"] if r % 2 == 0 else ["new", "old"]):
        out = subprocess.run([bins[k], "--ntdll-start", ntdll, bench, *names], capture_output=True, text=True, errors="replace", env=homes[k]).stdout
        for line in out.replace("\r", "").splitlines():
            f = line.split("\t")
            if len(f) == 3 and f[0] in names:
                vals[k][f[0]].append(float(f[1]))
for n in names:
    o, w = vals["old"][n], vals["new"][n]
    if not o or not w:
        print(f"{n}: 没量到")
        continue
    ratios = [b / a for a, b in zip(o, w)]
    faster = sum(1 for x in ratios if x < 1)
    print(f"{n}: 改之前 {statistics.median(o):.1f}  改之后 {statistics.median(w):.1f}  成对比值中位 {statistics.median(ratios):.4f}  新的快 {faster}/{len(ratios)} 轮")
