# SPDX-License-Identifier: MIT
"""照 small.sh 的计分法报底，再按题目的顺序逐行比，包括重复的 ready 和行尾空格。"""
from collections import Counter
from difflib import SequenceMatcher
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
CHILD = HERE / "windows-2025.txt"
WOW = HERE / "windows-2025-32.txt"
SWAP = HERE.parent / "farswap/windows-2025.txt"


def lines(path):
    return path.read_text(encoding="utf-8").splitlines()


def check(answer, actual):
    want, got = lines(answer), lines(actual)
    same = sum((Counter(want) & Counter(got)).values())
    print(f"{actual.name} 逐字相同 {same}/{len(want)}，实得 {len(got)} 行")
    # 只接受两份真机实际见过的快照。销毁消息本身仍逐字比。
    close = {s for path in (CHILD, WOW) for s in lines(path) if s.startswith("close/helper-tree ")}
    keys = lambda rows: [s.partition(" ")[0] for s in rows]
    ok = True
    for kind, i, end, j, stop in SequenceMatcher(None, keys(want), keys(got), autojunk=False).get_opcodes():
        if kind != "equal":
            for n in range(i, end):
                print(f"  缺答案第 {n+1} 行 {want[n]!r}")
            for n in range(j, stop):
                print(f"  多实得第 {n+1} 行 {got[n]!r}")
            ok = False
            continue
        for a, b in zip(range(i, end), range(j, stop)):
            if want[a] == got[b]:
                continue
            if want[a] in close and got[b] in close:
                print(f"  第 {a+1} 行是另一种已见的关窗时机")
                continue
            ok = False
            print(f"  答案 {a+1} {want[a]!r}\n  实得 {b+1} {got[b]!r}")
    return ok


if __name__ == "__main__":
    if len(sys.argv) == 1:
        sys.exit(not check(CHILD, WOW))
    work = Path(sys.argv[1])
    pairs = [(CHILD, "farchild"), (WOW, "farchild-32"), (SWAP, "farswap")]
    results = [check(answer, work / (name + ".txt")) for answer, name in pairs]
    sys.exit(not all(results))
