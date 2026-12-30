# SPDX-License-Identifier: LGPL-2.1-or-later
"""只查 B175 原表哪些槽接了实现，不代替独立的 SDK 核验。"""
from pathlib import Path
import re

root = Path(__file__).resolve().parents[2]
doc = (root / 'docs/research/webview2-order.md').read_text()
slots = re.findall(r'`(\w+)\.(\w+)`', doc.split('| 顺序 | 场景 | 接口槽 |')[1])
if len(slots) != 108 or len(set(slots)) != len(slots):
    raise SystemExit('原表应有 108 个不同的槽')
abi = (root / 'base/dlls/webview/abi.h').read_text()
before = {*range(1, 23), *range(25, 29), 51, *range(54, 60), 79, 82}
first = {*range(34, 51), 68, 69, 80, 81, 83, 84, 85}
third = {*range(87, 91), *range(95, 109)}
second = set(range(1, 109)) - before - first - third
for i, (table, method) in enumerate(slots, 1):
    block = abi.split(f' vt_{table} = ', 1)[1].split('};', 1)[0]
    target = re.search(rf'\.{method} = (\w+),', block)
    if not target or target[1].startswith('missing') != (i in second or i in third):
        raise SystemExit(f'第 {i} 槽 {table}.{method} 和分档不符')
print(f'原表 108，已接 {len(before)}，本轮第一档 {len(first)}，第二档 {len(second)}，第三档 {len(third)}')
