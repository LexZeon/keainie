# SPDX-License-Identifier: MIT
"""按 d2daa.c 的行名和 d2ddash.c 的出题次序比较，不用误差门槛。"""

from pathlib import Path
import sys

ROOT = Path(__file__).parent


def lines(path):
    rows = Path(path).read_text(encoding="utf-8-sig").splitlines()
    # 仓库里的两份真机答案只存数据行。
    if Path(path).name == "windows-2025.tsv" and rows and rows[-1] != "END":
        return rows
    if not rows or rows[-1] != "END":
        raise ValueError(f"{path} 没有 END")
    return rows[:-1]


def pixels(path):
    result = {}
    for row in lines(path):
        key, value = row.split("\t")
        if key in result or len(value) != 48:
            raise ValueError(row)
        result[key] = bytes.fromhex(value)
    return result


def aa(path):
    ref = pixels(ROOT / "d2daa/windows-2025.tsv")
    ours = pixels(path)
    rows = points = peak = 0
    for key in dict.fromkeys([*ref, *ours]):
        if ref.get(key) == ours.get(key):
            continue
        rows += 1
        diff = []
        for x, (a, b) in enumerate(zip(ref.get(key, bytes(24)), ours.get(key, bytes(24)))):
            if a != b:
                diff.append(f"x{x} {a}→{b}")
                peak = max(peak, abs(a-b))
                points += 1
        print(key, *diff)
    print(f"真机 {len(ref)} 行，实测 {len(ours)} 行，缺 {len(ref.keys()-ours.keys())}，"
          f"多 {len(ours.keys()-ref.keys())}，共差 {rows} 行 {points} 点，最大 {peak}")
    return rows


def widths(path):
    result = []
    for row in lines(path):
        if not row.startswith("线宽"):
            continue
        key, hr, *values = row.split()
        if hr != "00000000" or len(values) != 72:
            raise ValueError(row)
        cells = []
        for i, value in enumerate(values):
            index, colour = value.split(":")
            if int(index) != i or colour != colour[:2]*4:
                raise ValueError(row)
            cells.append(int(colour[:2], 16))
        result.append((key, cells))
    return result


def dash(path):
    ref = widths(ROOT / "d2ddash/windows-2025.tsv")
    ours = widths(path)
    if [k for k, _ in ours] != [k for k, _ in ref]:
        raise ValueError("线宽题缺行或顺序不同")
    rows = 0
    for kind in range(3):
        peak = count = 0
        for j, ((key, a), (_, b)) in enumerate(zip(ref, ours)):
            if not key.startswith(f"线宽{kind}") or a == b:
                continue
            rows += 1
            bad = [f"{i}格 {x}→{y}" for i, (x, y) in enumerate(zip(a, b)) if x != y]
            print(key, "斜切" if j%2 else "放大", *bad)
            peak = max(peak, max(abs(x-y) for x, y in zip(a, b)))
            count += len(bad)
        print(f"线宽{kind} 差 {count} 格，最大 {peak}")
    return rows


if __name__ == "__main__":
    errors = aa(sys.argv[1])
    if len(sys.argv) > 2:
        errors += dash(sys.argv[2])
    sys.exit(int(errors != 0))
