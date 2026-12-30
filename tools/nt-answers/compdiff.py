# SPDX-License-Identifier: MIT
# 和 compscore 同一套分段、忽略项和扣分规则。只归类，不增减分数。
from collections import Counter
from difflib import SequenceMatcher
from io import StringIO
from pathlib import Path
import re
import sys

from compscore import observations, score, sections


def report(path):
    ref = sections(Path(__file__).with_name("dcomp").joinpath("windows-2025.tsv").read_text())
    by_name = {name: (rows, code) for name, rows, code in sections(path.read_text())}
    totals = Counter()
    for name, rows, code in ref:
        got, status = by_name.get(name, ([], None))
        ok, count, same, size = score(name, rows, got, StringIO())
        a, p = observations(name, rows)
        b, q = observations(name, got)
        kinds = Counter()
        for op, lo, hi, _, _ in SequenceMatcher(None, a, b, autojunk=False).get_opcodes():
            if op == "equal":
                continue
            for line in a[lo:hi]:
                if re.fullmatch(r"(adapter|factory|ctx|d|tex|surface) (add \d+ )?release \d+", line):
                    kinds["引用"] += 1
                elif line.startswith("offset "):
                    kinds["偏移"] += 1
                else:
                    kinds["调用"] += 1
        # 计分器对多出的行扣分，最低 0 分。
        kinds["多行"] = count - ok - sum(kinds.values())
        kinds["取点"] = size - same
        kinds["退出"] = int(status != code)
        totals.update(kinds)
        print(name, *(f"{k}={v}" for k, v in sorted(kinds.items()) if v))
        colors = Counter((key[0].split()[0], color, q.get(key, "-"))
                         for key, color in p.items() if q.get(key) != color)
        for (frame, expected, actual), n in sorted(colors.items()):
            print(" ", frame, expected, actual, n)
    print(path, *(f"{k}={v}" for k, v in sorted(totals.items()) if v), "共", sum(totals.values()))


if __name__ == "__main__":
    for arg in sys.argv[1:]:
        report(Path(arg))
