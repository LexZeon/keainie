# SPDX-License-Identifier: MIT
"""按题名逐字比 CB/*。参数是底座、ntdll.dll、旧题的 exe。只跑无窗口底座。"""
from pathlib import Path
import os
import subprocess
import sys

if not os.environ.get("KEAINIE_HOME"):
    sys.exit("先给底座指定临时家")
base, ntdll, probe = sys.argv[1:]
env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_SCALE="1")
source = Path(__file__).parents[1] / "nt-answers/chromium/caption.windows-2025.txt"
expected = source.read_text().splitlines()
actual = {}
for part in "rect close min max help kid more".split():
    lines = subprocess.check_output(
        [base, "--ntdll-start", ntdll, probe, part], env=env, text=True, timeout=55
    ).splitlines()
    for line in lines:
        key = line.partition("\t")[0]
        if key in actual:
            sys.exit(f"重复答了 {key}")
        actual[key] = line

matches = 0
for line in expected:
    answer = actual.pop(line.partition("\t")[0], "缺答")
    if answer == line:
        matches += 1
    else:
        print("-", line)
        print("+", answer)
for answer in actual.values():
    print("多答", answer)
print(f"相同 {matches}/{len(expected)}，多答 {len(actual)}")
sys.exit(int(matches != len(expected) or bool(actual)))
