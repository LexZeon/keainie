# SPDX-License-Identifier: MIT
"""翻命令串（把程序录的命令变成 Metal 的）时，处理器的时间花在哪一种命令、哪一道手续上：读交完记录旁边的 .costs。

先让它记：往 <交完记录>.ctl 里写一行 `cost 300`（接下来 300 帧），记完它往 .costs 里追加一段「账」。
用法：python3 -I costs.py <.costs> [每段几行，默认 26]
一行是：名字、每帧几次、每帧几微秒、每次几微秒。种类的名字照 base/d3d12/kgpu.h 里的次序；有中文名字的是手续（开编码器、绑管线……），
不在任何一种命令里的那点时间不算（库里记在第 0 号）。
"""
import re
import sys
from pathlib import Path

if len(sys.argv) not in (2, 3):
    sys.exit(__doc__)
rows = int(sys.argv[2]) if len(sys.argv) > 2 else 26
names, number = {}, -1
for line in (Path(__file__).resolve().parents[2] / "base/d3d12/kgpu.h").read_text(encoding="utf-8").splitlines():
    m = re.match(r"\s*KGPU_OP_(\w+)\s*(?:=\s*(\d+))?\s*,", line)
    if m:
        number = int(m.group(2)) if m.group(2) else number + 1
        names[number] = m.group(1)

parts = []  # 每段：几帧、各样（名字、几次、几纳秒）
for line in Path(sys.argv[1]).read_text(encoding="utf-8", errors="replace").splitlines():
    p = line.split()
    if p[:1] == ["账"]:
        parts.append((max(1, int(p[1])), []))
    elif len(p) == 4 and parts and p[0] != "0":
        parts[-1][1].append((names.get(int(p[0]), p[0]) if p[1] == "-" else p[1], int(p[2]), int(p[3])))
if not parts:
    sys.exit("里面没有账")
for frames, items in parts:
    print(f"{frames} 帧，每帧合计 {sum(spent for *_, spent in items) / frames / 1e6:.2f} 毫秒")
    for name, times, spent in sorted(items, key=lambda one: -one[2])[:rows]:
        print(f"  {name:28} {times / frames:7.1f} 次 {spent / frames / 1e3:7.0f} 微秒  每次 {spent / max(1, times) / 1e3:.2f}")
