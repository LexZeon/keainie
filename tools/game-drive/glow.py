# SPDX-License-Identifier: MIT
"""菜单里亮的是哪一项：每一项后面的光晕各量一小块的平均亮度，要的那项亮、别的都暗才答 0。按键以前先看清高亮在哪，免得按进「新游戏」。

用法：python3 -I glow.py <截图> --x <左>:<右> --rows <y,y,…> [--want 第几项，默认 1] [--on 40] [--off 20] [--width 800]

坐标是截图缩到 --width 宽以后的；每项量 x 从左到右、y 上下各 3 行。先不给 --want 跑一遍看打出来的亮度，再定 --on、--off。缩图用系统的 sips。
"""
import argparse
import os
import struct
import subprocess
import sys
import tempfile

ap = argparse.ArgumentParser(usage=__doc__)
ap.add_argument("picture")
ap.add_argument("--x", required=True)
ap.add_argument("--rows", required=True)
ap.add_argument("--want", type=int, default=1)
ap.add_argument("--on", type=float, default=40)
ap.add_argument("--off", type=float, default=20)
ap.add_argument("--width", type=int, default=800)
a = ap.parse_args()
left, right = map(int, a.x.split(":"))
rows = [int(y) for y in a.rows.split(",")]

with tempfile.TemporaryDirectory() as folder:
    small = os.path.join(folder, "small.bmp")
    if subprocess.run(["sips", "--resampleWidth", str(a.width), "-s", "format", "bmp", a.picture, "--out", small], capture_output=True).returncode:
        sys.exit("读不了这张截图")
    data = open(small, "rb").read()
start = struct.unpack("<I", data[10:14])[0]
width, height = struct.unpack("<ii", data[18:26])  # 高是负数的从上往下存
step = struct.unpack("<H", data[28:30])[0] // 8
stride = (width * step + 3) // 4 * 4
if not (0 <= left < right <= width and all(3 <= y < abs(height) - 3 for y in rows) and 1 <= a.want <= len(rows)):
    sys.exit(f"量的地方落在图外面了（图是 {width}×{abs(height)}）")


def bright(x, y):
    at = start + (y if height < 0 else height - 1 - y) * stride + x * step
    return sum(data[at : at + 3]) / 3


glow = [sum(bright(x, y) for x in range(left, right) for y in range(row - 3, row + 4)) / (7 * (right - left)) for row in rows]
print("各项的亮度", [round(g) for g in glow])
others = glow[: a.want - 1] + glow[a.want :]
sys.exit(0 if glow[a.want - 1] > a.on and all(g < a.off for g in others) else 1)
