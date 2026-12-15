# SPDX-License-Identifier: MIT
"""看真程序在底座上画出来的样子（ADR 0294）：用假输入的 `picture` 按格子取头一个窗口的颜色，拼成一张小 PNG。

用法：
  python3 -I grid-picture.py script <输出的假输入脚本> [宽 高 步长 等几毫秒]
      写一份假输入脚本：先等（默认 7000 毫秒），再从 (步长/2, 步长/2) 起每隔「步长」取一个点（默认 1280×720、16）
  python3 -I grid-picture.py png <底座跑出来的标准输出> <输出的 PNG> [放大几倍]
      把 `MacInput/picture\t<x>,<y>=<RRGGBB>` 那些行拼成 PNG（默认每个点放大 4 倍）

跑程序：KEAINIE_BASE_FAKE_INPUT=<脚本> keainie-base --ntdll-start <ntdll.dll> <程序> ... > out.txt
（不能带 KEAINIE_BASE_HEADLESS，要开窗口；ADR 0294 那一轮拿它看出 DOOM Retro 的标题画面挤在窗口下面六成。）
只用标准库：写 PNG 用 zlib 和 struct，不装别的。
"""
import struct
import sys
import zlib


def script(path, width=1280, height=720, step=16, wait=7000):
    with open(path, "w", encoding="utf-8") as out:
        out.write(f"wait {wait}\n")
        for y in range(step // 2, height, step):
            for x in range(step // 2, width, step):
                out.write(f"picture {x} {y}\n")


def png(log, path, scale=4):
    points = {}
    with open(log, encoding="utf-8", errors="replace") as lines:
        for line in lines:
            if not line.startswith("MacInput/picture\t"):
                continue
            where, color = line.split("\t", 1)[1].strip().split("=")
            x, y = (int(v) for v in where.split(","))
            points[(x, y)] = bytes.fromhex(color)
    if not points:
        sys.exit("输出里没有 MacInput/picture 行")
    xs = sorted({x for x, _ in points})
    ys = sorted({y for _, y in points})
    raw = b""
    for y in ys:
        row = b"".join(points.get((x, y), b"\0\0\0") * scale for x in xs)
        raw += (b"\0" + row) * scale

    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", len(xs) * scale, len(ys) * scale, 8, 2, 0, 0, 0)
    with open(path, "wb") as out:
        out.write(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw)) + chunk(b"IEND", b""))
    print(f"{len(xs)}×{len(ys)} 个点 → {path}")


if __name__ == "__main__":
    if len(sys.argv) >= 3 and sys.argv[1] == "script":
        script(sys.argv[2], *(int(v) for v in sys.argv[3:7]))
    elif len(sys.argv) >= 4 and sys.argv[1] == "png":
        png(sys.argv[2], sys.argv[3], *(int(v) for v in sys.argv[4:5]))
    else:
        sys.exit(__doc__)
