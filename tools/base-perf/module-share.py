#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""一段时间里正在跑的线程落在哪些模块上（ADR 0299）。

用法（python3 -I 跑）：module-share.py <分账文件> <从第几秒> <到第几秒> [前几名，默认 25] [--by=module|thread|symbol|thread-module|via] [--only=文字]
  分账文件是带 `--features count` 的底座在 KEAINIE_BASE_PROFILE 指的文件里每秒追加的累计表（base/crates/host/src/profile.rs）：
  块头 `@ <纳秒>\t<取了几轮>`，每行 `<win 或 mac> <名字>\t<函数>\t<线程>\t<经由>\t<几次>`（ADR 0301；ADR 0300 的少了经由、以前的只有 `<模块>\t<几次>` 也认）。
  取「从」「到」以前最后的那两块相减。--by 按什么分：模块（默认）、线程、Mac 库里的函数（模块加函数）、线程加模块、
  经由（模块加函数，再加顺着帧指针往上的库，从里往外）。--only 只看模块、函数、线程、经由里带这段文字的。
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
            *key, n = line.split("\t")
            key = (key + ["-", "-", "-"])[:4]
            out[-1][2][tuple(key)] = int(n)
    return out


GROUPS = {
    "module": lambda k: k[0],
    "thread": lambda k: k[2],
    "symbol": lambda k: f"{k[0]}  {k[1]}" if k[1] != "-" else k[0],
    "thread-module": lambda k: f"{k[2]}  {k[0]}",
    "via": lambda k: f"{k[0]}  {k[1]}  <  {k[3]}" if k[1] != "-" else f"{k[0]}  <  {k[3]}",
}


def main():
    flags = [a for a in sys.argv[1:] if a.startswith("--by=")]
    only = [a[7:] for a in sys.argv[1:] if a.startswith("--only=")]
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    path, t0, t1 = args[0], float(args[1]), float(args[2])
    top = int(args[3]) if len(args) > 3 else 25
    group = GROUPS[flags[-1][5:] if flags else "module"]
    got = blocks(path)
    a = [b for b in got if b[0] <= t0]
    b = [b for b in got if b[0] <= t1]
    if not a or not b or a[-1] is b[-1]:
        sys.exit("这一段里没有两块可以相减")
    (s0, r0, c0), (s1, r1, c1) = a[-1], b[-1]
    rounds = r1 - r0
    raw = {k: v - c0.get(k, 0) for k, v in c1.items() if v - c0.get(k, 0) > 0}
    total = sum(raw.values())
    print(f"{s0:.1f}～{s1:.1f} 秒，取了 {rounds} 轮，{total} 次在跑，平均 {total / rounds:.2f} 条线程在跑")
    for kind in ("win", "mac", "别处"):
        n = sum(v for k, v in raw.items() if k[0].split(" ")[0] == kind)
        print(f"  {kind}\t{n / total * 100:5.1f}%\t{n / rounds:.3f} 个核")
    diff = {}
    for k, v in raw.items():
        if only and not any(o in "\t".join(k) for o in only):
            continue
        diff[group(k)] = diff.get(group(k), 0) + v
    for name, n in sorted(diff.items(), key=lambda kv: -kv[1])[:top]:
        print(f"{n / total * 100:5.1f}%\t{n / rounds:.3f}\t{name}")


if __name__ == "__main__":
    main()
