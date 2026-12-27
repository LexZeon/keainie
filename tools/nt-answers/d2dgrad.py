#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""比 d2dgrad.c 两份答案：画出来的颜色每格差 4 以内算一样（真 Windows 查的是一条贴图，自己就有一两级的舍入）。
用法：d2dgrad.py <真 Windows> <我们>"""
import sys


def near(a, b, limit=4):
    if a == b:
        return True
    x, y = a.split(), b.split()
    if len(x) != len(y):
        return False
    for p, q in zip(x, y):
        if p == q:
            continue
        if ':' not in p or ':' not in q or p.split(':')[0] != q.split(':')[0]:
            return False
        p, q = bytes.fromhex(p.split(':')[1]), bytes.fromhex(q.split(':')[1])
        if max(abs(i - j) for i, j in zip(p, q)) > limit:
            return False
    return True


if __name__ == "__main__":
    real, ours = (open(p, encoding='utf-8').read().split('\n') for p in sys.argv[1:3])
    bad = [i for i in range(max(len(real), len(ours))) if i >= min(len(real), len(ours)) or not near(real[i], ours[i])]
    for i in bad:
        print('真', real[i] if i < len(real) else None)
        print('我', ours[i] if i < len(ours) else None)
    print(f'{len(real) - 1} 行，不一样 {len(bad)}')
    sys.exit(bool(bad))
