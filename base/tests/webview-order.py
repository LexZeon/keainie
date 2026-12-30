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
# 前四轮分三档的经过在同一份文档。ADR 0403 以后只剩这几个没有办法做的。
left = {76, 88, 89, 90, 99, 108}
for i, (table, method) in enumerate(slots, 1):
    block = abi.split(f' vt_{table} = ', 1)[1].split('};', 1)[0]
    target = re.search(rf'\.{method} = (\w+),', block)
    if not target or target[1].startswith('missing') != (i in left):
        raise SystemExit(f'第 {i} 槽 {table}.{method} 和文档不符')
print(f'原表 108，还空着 {len(left)}')
