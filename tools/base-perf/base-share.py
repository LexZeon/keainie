#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""底座这一层在一段时间里花了多少（ADR 0297）：读带 `count` 编的底座写的 KEAINIE_BASE_COUNT 文件。

用法（python3 -I 跑）：base-share.py <记账文件> <从第几秒> <到第几秒> [每秒几帧]

文件里每秒一块累计表（块头 `@ 纳秒`，每行 `名字 次数 纳秒`）。取离两头最近的两块相减，打每秒在底座里花的毫秒（100% 是一个核
一直在底座里）、每秒进几次系统调用，再按花的时间列前 15 种。给了每秒几帧的，再折成每帧。
"""
import sys


def blocks(path):
    out, cur = [], None
    for line in open(path, encoding="utf-8"):
        line = line.rstrip("\n")
        if line.startswith("@ "):
            cur = (int(line[2:]), {})
            out.append(cur)
        elif cur and line:
            name, calls, nanos = line.split("\t")
            cur[1][name] = (int(calls), int(nanos))
    return out


def main():
    path, t0, t1 = sys.argv[1], float(sys.argv[2]) * 1e9, float(sys.argv[3]) * 1e9
    fps = float(sys.argv[4]) if len(sys.argv) > 4 else None
    bs = blocks(path)
    a = min(bs, key=lambda b: abs(b[0] - t0))
    b = min(bs, key=lambda b: abs(b[0] - t1))
    secs = (b[0] - a[0]) / 1e9
    if secs <= 0:
        sys.exit("这一段不到一秒")
    diff = {n: (c - a[1].get(n, (0, 0))[0], ns - a[1].get(n, (0, 0))[1]) for n, (c, ns) in b[1].items()}
    calls = sum(c for c, _ in diff.values())
    nanos = sum(ns for _, ns in diff.values())
    line = f"base_ms_per_s={nanos / 1e6 / secs:.1f}\tcalls_per_s={calls / secs:.0f}"
    if fps:
        line += f"\tbase_ms_per_frame={nanos / 1e6 / secs / fps:.3f}\tcalls_per_frame={calls / secs / fps:.1f}"
    print(line)
    print(f"# {secs:.1f} 秒；按花的时间：")
    for n, (c, ns) in sorted(diff.items(), key=lambda kv: -kv[1][1])[:15]:
        if c:
            print(f"#   {n:40} {c / secs:9.0f} 次/秒  {ns / 1e6 / secs:7.2f} ms/秒  每次 {ns / c:8.0f} ns")


if __name__ == "__main__":
    main()
