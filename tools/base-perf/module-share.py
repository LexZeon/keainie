#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""一段时间里正在跑的线程落在哪些模块上（ADR 0299）。

用法（python3 -I 跑）：module-share.py <分账文件> <从第几秒> <到第几秒> [前几名，默认 25]
  分账文件是带 `--features count` 的底座在 KEAINIE_BASE_PROFILE 指的文件里每秒追加的累计表（base/crates/host/src/profile.rs）：
  块头 `@ <纳秒>\t<取了几轮>`，每行 `<win 或 mac> <名字>\t<几次>`。取「从」「到」以前最后的那两块相减。
打：每轮平均几条线程在跑（1 就是平均占一个核），再按模块从多到少：占几成、平均占几个核。Windows 的映像（win）、Mac 的库（mac）、
别处（Windows 代码自己申请、写进去的）分开小计。
"""
import sys


def blocks(path):
    out = []
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if line.startswith("@ "):
            ns, rounds = line[2:].split("\t")
            out.append((int(ns) / 1e9, int(rounds), {}))
        elif "\t" in line and out:
            name, n = line.rsplit("\t", 1)
            out[-1][2][name] = int(n)
    return out


def main():
    path, t0, t1 = sys.argv[1], float(sys.argv[2]), float(sys.argv[3])
    top = int(sys.argv[4]) if len(sys.argv) > 4 else 25
    got = blocks(path)
    a = [b for b in got if b[0] <= t0]
    b = [b for b in got if b[0] <= t1]
    if not a or not b or a[-1] is b[-1]:
        sys.exit("这一段里没有两块可以相减")
    (s0, r0, c0), (s1, r1, c1) = a[-1], b[-1]
    rounds = r1 - r0
    diff = {k: v - c0.get(k, 0) for k, v in c1.items() if v - c0.get(k, 0) > 0}
    total = sum(diff.values())
    print(f"{s0:.1f}～{s1:.1f} 秒，取了 {rounds} 轮，{total} 次在跑，平均 {total / rounds:.2f} 条线程在跑")
    for kind in ("win", "mac", "别处"):
        n = sum(v for k, v in diff.items() if k.split(" ")[0] == kind)
        print(f"  {kind}\t{n / total * 100:5.1f}%\t{n / rounds:.3f} 个核")
    for name, n in sorted(diff.items(), key=lambda kv: -kv[1])[:top]:
        print(f"{n / total * 100:5.1f}%\t{n / rounds:.3f}\t{name}")


if __name__ == "__main__":
    main()
