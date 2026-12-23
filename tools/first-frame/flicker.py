# SPDX-License-Identifier: MIT
# -*- coding: utf-8 -*-
"""flicker.py <帧文件夹>：突然多出来一大块纯黑、后来又没了的就是闪黑。打出有几次，每次从第几毫秒到第几毫秒、多大、在哪一块。
录到最后还没退下去的单独说一声，不算闪。"""
import os
import subprocess
import sys

W, H, STEP = 480, 270, 4  # 1920×1080 的录屏缩成四分之一看


def main():
    folder = sys.argv[1]
    names = sorted(n for n in os.listdir(folder) if n.endswith(".jpg"))
    if not names:
        return "一帧也没有"
    data = b"".join(open(os.path.join(folder, n), "rb").read() for n in names)
    raw = subprocess.run(["ffmpeg", "-v", "error", "-f", "image2pipe", "-c:v", "mjpeg", "-i", "-", "-vf",
                          f"scale={W}:{H}:flags=neighbor,format=rgb24", "-f", "rawvideo", "-"], input=data, capture_output=True, check=True).stdout
    size, times = W * H * 3, [int(n[:-4]) for n in names]
    if len(raw) != size * len(names):
        return f"{len(names)} 张只解出 {len(raw) / size:.1f} 张"
    dark = [bytes(max(raw[at + i:at + i + 3]) < 6 for i in range(0, size, 3)) for at in range(0, len(raw), size)]
    open_runs, found = [], []
    for i in range(1, len(dark)):
        still = []
        for start, cells in open_runs:
            if sum(dark[i][c] for c in cells) < len(cells) * 0.3:
                found.append((start, i, cells))
            else:
                still.append((start, cells))
        open_runs = still
        new = [c for c in range(W * H) if dark[i][c] and not dark[i - 1][c]]
        if len(new) > 150:
            open_runs.append((i, new))
    print(f"帧 {len(names)}，闪黑 {len(found)} 次" + (f"，录到最后还黑着的 {len(open_runs)} 块" if open_runs else ""))
    for start, end, cells in found:
        xs, ys = [c % W * STEP for c in cells], [c // W * STEP for c in cells]
        print(f"  {times[start]} 到 {times[end]} 毫秒（{times[end] - times[start]}），{len(cells) * STEP * STEP} 像素，"
              f"范围 {min(xs)},{min(ys)} 到 {max(xs) + STEP},{max(ys) + STEP}，{names[start]}")
    return None


sys.exit(main())
