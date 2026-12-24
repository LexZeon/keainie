# SPDX-License-Identifier: MIT
"""现在在关卡里还是在菜单、加载画面：看交完记录（KEAINIE_D3D12_SUBMIT_LOG）里最近一百来帧平均直接画了几次、算了几次。

用法：python3 -I inside.py <交完记录> <直接画多于几次> <算多于几次>

两样都多于给的数答 0。数怎么定：在菜单里、关卡里各跑一遍看打出来的数，取中间。截图的大小、亮度说明不了：过场、加载画面也可以很亮。
"""
import os
import sys

if len(sys.argv) != 4:
    sys.exit(__doc__)
path, draws, computes = sys.argv[1], float(sys.argv[2]), float(sys.argv[3])
with open(path, "rb") as log:
    log.seek(max(0, os.path.getsize(path) - 1_500_000))  # 只看末尾一段，记录可以有几百兆
    lines = log.read().decode("utf-8", "replace").split("\n")[1:]
frames, now = [], [0, 0]
for line in lines:
    words = line.split()
    if words[:1] == ["交"] and len(words) > 9 and words[3].isdigit() and words[9].isdigit():
        now[0] += int(words[3])
        now[1] += int(words[9])
    elif words[:1] == ["交帧"]:
        frames.append(now)
        now = [0, 0]
frames = frames[-100:]
drawn, computed = (sum(f[i] for f in frames) / max(1, len(frames)) for i in (0, 1))
print(f"最近 {len(frames)} 帧，每帧直接画 {drawn:.1f} 次、算 {computed:.1f} 次")
sys.exit(0 if len(frames) >= 60 and drawn > draws and computed > computes else 1)
