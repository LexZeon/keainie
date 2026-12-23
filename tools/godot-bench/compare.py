#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""两个文件夹里同名的图逐张比：compare.py <文件夹 a> <文件夹 b>。要 ffmpeg（只用来把 PNG 解成像素）。"""
import os, subprocess, sys


def pixels(path):
    return subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-f", "rawvideo", "-pix_fmt", "rgb24", "-"], capture_output=True, check=True).stdout


a, b = sys.argv[1:3]
alone = []
for name in sorted(os.listdir(a)):
    if not name.endswith(".png"):
        continue
    if not os.path.exists(os.path.join(b, name)):
        alone.append(name)
        continue
    x, y = pixels(os.path.join(a, name)), pixels(os.path.join(b, name))
    if len(x) != len(y):
        print("%-18s 大小不一样" % name)
        continue
    d = [abs(p - q) for p, q in zip(x, y)]
    print("%-18s 平均差 %.2f，差 8 以上的 %.2f%%，最大 %d" % (name, sum(d) / len(d), 100 * sum(v > 8 for v in d) / len(d), max(d)))
if alone:
    print("另一边没有的：" + " ".join(alone))
