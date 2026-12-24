# SPDX-License-Identifier: MIT
"""列出某个前缀下没对的题：底座的答案和真 Windows 的（2022 一行，2025 不一样再一行），逐个字段标出不一样的（ADR 0252）。
用法：python3 -I wrong.py <底座的答案.tsv> <标准答案> <题名前缀> [最多几道]
底座的答案是整卷的 whole.tsv，或者 one.sh 跑一份小题的输出。标准答案是文件夹（里面的 windows-20*.tsv）；也可以是一个文件（刚从 CI 取回来的，
或者 tools/ask-windows/ask.sh 的结果，行头的「答 」会去掉）。答案太长的只打头一处不一样的地方前后那一段。全对答 0，有没对的答 1，
一道都没比（题名前缀写错、文件夹里没有标准答案）答 2。"""
import sys
from pathlib import Path

WIDE = 400  # 比这长的答案只打一段


def load(p):
    d = {}
    for line in Path(p).read_text(encoding="utf-8", errors="replace").splitlines():
        if "\t" in line:
            k, v = line.removeprefix("答 ").split("\t", 1)
            d[k] = v
    return d


def part(text, start):
    """从 start 前面一点起的一段；短的整条打"""
    if len(text) <= WIDE:
        return text
    start = max(0, min(start - 40, len(text) - WIDE))
    return ("…" if start else "") + text[start : start + WIDE] + ("…" if start + WIDE < len(text) else "")


if len(sys.argv) not in (4, 5):
    sys.exit(__doc__)
base = load(sys.argv[1])
where = Path(sys.argv[2])
refs = {f.stem: load(f) for f in (sorted(where.glob("windows-20*.tsv")) if where.is_dir() else [where])}
prefix, most = sys.argv[3], int(sys.argv[4]) if len(sys.argv) > 4 else 40
names = sorted({k for r in refs.values() for k in r if k.startswith(prefix)})
if not names:
    print(f"{prefix}：一道都没比，{where} 里没有以它开头的题", file=sys.stderr)
    sys.exit(2)
wrong = [k for k in names if not any(r.get(k) == base.get(k) for r in refs.values())]
print(f"{prefix}：{len(names)} 道，没对 {len(wrong)} 道")
for k in wrong[:most]:
    got = base.get(k, "（没答）")
    print(f"- {k}")
    shown = set()
    for version, r in refs.items():
        want = r.get(k)
        if want is None or want in shown:
            continue
        first = next((i for i, (x, y) in enumerate(zip(got, want)) if x != y), min(len(got), len(want)))
        if not shown:
            print(f"    底座  {part(got, first)}")
        shown.add(want)
        a, b = got.split(" "), want.split(" ")
        marks = [y for x, y in zip(a, b) if x != y] + b[len(a):]
        print(f"    {version[-4:]}  {part(want, first)}")
        print(f"          不一样：{' '.join(marks)[:200]}")
sys.exit(bool(wrong))
