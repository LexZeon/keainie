# SPDX-License-Identifier: MIT
"""标题栏改前改后交替量，参数是两份底座、ntdll.dll、captioncost.exe。"""
from statistics import median
import os
import subprocess
import sys

if not os.environ.get("KEAINIE_HOME"):
    sys.exit("先给底座指定临时家")
old, new, ntdll, probe = sys.argv[1:]
for scale in ("1", "2"):
    env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_SCALE=scale)
    times = {}
    for i in range(12):
        for version in (i % 2, 1 - i % 2):
            base = (old, new)[version]
            rows = subprocess.check_output([base, "--ntdll-start", ntdll, probe], env=env, text=True, timeout=30)
            for row in rows.splitlines():
                key, value, count, moves = row.split()
                if key == "move" and moves != count:
                    sys.exit(f"应收到 {count} 次，实收 {moves} 次")
                times.setdefault((key, version), []).append(float(value))
    for key in ("null", "hit", "move"):
        before, after = (median(times[key, v]) for v in (0, 1))
        print(f"{scale} {key} {before:.2f} {after:.2f} {(after / before - 1):+.2%}")
