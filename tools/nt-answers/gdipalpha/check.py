# SPDX-License-Identifier: MIT
"""按 gdipalpha 真机原卷核透明度，按 Graphics::SetClip 核框外和框内。
用法：python3 check.py 同一份程序的--pixels输出 --clip输出 [--layout输出]。只比本机两张图，不替代真机逐点答案。
"""
import sys
from pathlib import Path


def read(path):
    lines = Path(path).read_text(encoding="ascii").splitlines()
    if len(lines) != 29 or lines[-1] != "GdipAlpha/END\tok":
        raise SystemExit(f"{path} 答卷不全")
    images = {}
    for line in lines[:-1]:
        key, data = line.split("\t")
        if key in images or len(data) != 64 * 32 * 8:
            raise SystemExit(f"{path} {key} 重复或像素数不对")
        images[key] = [int(data[i:i + 8], 16) for i in range(0, len(data), 8)]
    return images


def check(full, clipped):
    keys = {line.split("\t")[0] for line in Path(__file__).with_name("windows-2025.tsv")
            .read_text(encoding="ascii").splitlines()} - {"GdipAlpha/END"}
    if full.keys() != keys or clipped.keys() != keys:
        raise SystemExit("题号不齐")
    for key, image in full.items():
        name = key.split("_", 1)[1]
        if name.startswith("gdi_"):
            continue  # 普通 GDI 不受 GDI+ 的 SetClip 影响
        solid = name in ("text", "text_cleartype", "line", "ellipse")
        touched = 0
        for i, (a, b) in enumerate(zip(image, clipped[key])):
            x, y = i % 64, i // 64
            inside = 13 <= x < 30 and 9 <= y < 19
            if not inside and b != 0x40102030:
                raise SystemExit(f"{key} ({x},{y}) 改了框外的底")
            # 两张底图只有第四字节不同。源颜色和覆盖率相同，框内 RGB 应当一致。
            if inside and (a ^ b) & 0xffffff:
                raise SystemExit(f"{key} ({x},{y}) 裁剪后颜色不同")
            painted = (a & 0xffffff) != 0x102030
            if inside and painted:
                touched += 1
            if solid and (a >> 24 != (255 if painted else 0) or
                          inside and b >> 24 != (255 if painted else 64)):
                raise SystemExit(f"{key} ({x},{y}) 笔画或空白处透明度不对")
        if not touched:
            raise SystemExit(f"{key} 框内没有画到")
    print("24 张 GDI+ 图裁剪正确，其中 8 张核过笔画和空白处的透明度")


def check_layout(path):
    expected = {f"Layout/{kind}_{half}_{hint}" for kind in ("dib", "ddb")
                for half in range(2) for hint in range(6)}
    for line in Path(path).read_text(encoding="ascii").splitlines():
        key, ink, *rest = line.split()
        if key not in expected or not ink.startswith("ink="):
            raise SystemExit(f"答卷多出或重复题号 {line}")
        expected.remove(key)
        above, below = map(int, ink[4:].split("/"))
        if min(above, below) <= 0 or rest != ["short=0", "noclip=0", "both=0", "restored=4"]:
            raise SystemExit(f"排版框未穿过字形、裁剪不符或未恢复 {line}")
    if expected:
        raise SystemExit(f"缺排版题 {sorted(expected)}")
    print("24 组排版框、NoClip、双裁剪和恢复均正确")


if __name__ == "__main__":
    check(read(sys.argv[1]), read(sys.argv[2]))
    if len(sys.argv) > 3:
        check_layout(sys.argv[3])
