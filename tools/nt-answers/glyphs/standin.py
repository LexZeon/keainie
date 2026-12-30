#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""从真 Windows 的答案 standin.windows-2025.txt 生成 base/crates/nt/src/standin.tsv（格式见 standin.rs）：
    python3 tools/nt-answers/glyphs/standin.py > base/crates/nt/src/standin.tsv"""
import pathlib
import re

EM = 2048
fonts = {}
for line in (pathlib.Path(__file__).parent / "standin.windows-2025.txt").read_text().splitlines():
    kind, key, rest = re.match(r"([A-Z]) (.+?\|\d+\|\d) (.*)$", line).groups()
    of = fonts.setdefault(key, {"M": [], "H": [], "W": {}, "N": [], "V": [], "S": {}})
    cells = rest.split()
    if kind in "MH":
        of[kind] = [int(c) for c in cells]
    elif kind == "V":
        of["V"] += [tuple(int(v) for v in c.split("/")) for c in cells[1:]]
    elif kind == "W":
        of["W"].update({int(cells[0], 16) + i: int(c) for i, c in enumerate(cells[1:]) if c != "-"})
        # 真机明确答缺字的另记。不能把相邻两段中间没问到的字也当成缺字。
        of["N"].extend(int(cells[0], 16) + i for i, c in enumerate(cells[1:]) if c == "-")
    else:
        of["S"][int(cells[0])] = [int(c) for c in cells[1:]]


def near(units, size):
    return int(units * size / EM + 0.5)


def packed(widths):
    """[(从哪个字起, 一串宽)]：中间空一两个的填 -，三个以上一样的写成 宽*几个"""
    runs = []
    for c in sorted(widths):
        if runs and c - runs[-1][0] - len(runs[-1][1]) < 3:
            runs[-1][1].extend(["-"] * (c - runs[-1][0] - len(runs[-1][1])))
            runs[-1][1].append(widths[c])
        else:
            runs.append((c, [widths[c]]))
    for first, row in runs:
        text = re.sub(r"\b(\d+)((?: \1\b){2,})", lambda m: f"{m[1]}*{1 + m[2].count(' ')}", " ".join(map(str, row)))
        yield f"W\t{first:x}\t{text}"


print("# 真 Windows（Server 2025）答的公开度量，tools/nt-answers/glyphs/standin.py 生成，别手改；格式见 standin.rs")
seen = {}
for key, of in fonts.items():
    name, weight, italic = key.split("|")
    up, down, average, widest, *more = of["M"]
    widths = of["W"]
    same = name == "Tahoma"
    # 等宽的西文字体，表里没有的字（框线这些）也这么宽
    other = average if name in ("Consolas", "Lucida Console") else 0
    row = ["T" if same else "M", up, down, *of["H"], average, widest, *more, other]
    print(*row[:1], name, weight, italic, *row[1:], sep="\t")
    if any(v != (near(up, i), near(down, i)) for i, v in enumerate(of["V"], 4)):
        print("V", " ".join("%d/%d" % v for v in of["V"]), sep="\t")
    if of["N"]:
        print("N", " ".join(f"{c:x}" for c in sorted(of["N"])), sep="\t")
    like = seen.setdefault(tuple(sorted(widths.items())), key)
    print(*(packed(widths) if like == key else [f"=\t{like}"]), sep="\n")
    for size, row in of["S"].items():
        odd = [f"{c:x}:{w}" for c, w in enumerate(row, 32) if w != near(widths[c], size)]
        if odd:
            print("O", size, " ".join(odd), sep="\t")
