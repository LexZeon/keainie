# SPDX-License-Identifier: MIT
"""ADR 0339。用无窗口底座跑 dpiscreens.c，参数是底座、ntdll.dll、题、画点题。"""
from pathlib import Path
import tempfile
import os
import subprocess
import sys

assert os.environ.get("KEAINIE_HOME")
env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_TEST_DISPLAYS="1,2")
out = subprocess.check_output([sys.argv[1], "--ntdll-start", *sys.argv[2:4]], env=env, text=True)
print(out, end="")
for view in range(1, 5):
    assert f"view={view} monitor=1" in out
    part = out.split(f"view={view} monitor=1")[1].split("edge")[0]
    assert "info=1" in part
    assert part.count("match=1") == 5
    if view < 3:
        assert "dpi=96,96 rect=1000,0,1800,600" in part
        assert " 2e" not in part
        continue
    assert "dpi=192,192 rect=1000,0,2600,1200" in part
    assert "dest=1 match=1 dpi=192 rect=1100,100 size=240,160" in part
    assert "pt=1107,109 popup=1107,109,192" in part
    assert "dest=0 match=1 dpi=96 rect=100,100 size=120,80" in part
    events = [line.strip().split(" wp=")[0] for line in part.splitlines() if " wp=" in line]
    if view == 3:
        assert events == ["P 2e0"] * 4
    else:
        # 微软只规定询问尺寸早于父窗换 DPI。它和子窗口的先后等真 Windows 的答案。
        assert len(events) == 24
        for i in range(0, len(events), 6):
            block = events[i:i+6]
            assert block.index("P 2e4") < block.index("P 2e0")
            block.remove("P 2e4")
            assert block == ["G 2e2", "C 2e2", "P 2e0", "C 2e3", "G 2e3"]
        assert "size=222,144" in part

if len(sys.argv) == 5:
    stage = Path(tempfile.mkdtemp(dir=env["KEAINIE_HOME"]))
    commands = stage / "in"
    commands.touch()
    env["KEAINIE_BASE_STAGE"] = str(stage)
    with subprocess.Popen([sys.argv[1], "--ntdll-start", sys.argv[2], sys.argv[4], "headless"],
                          stdout=subprocess.PIPE, text=True, env=env) as run:
        for line in run.stdout:
            print(line, end="")
            if line.startswith(("screens ", "left ", "move ")):
                with commands.open("a") as stream:
                    stream.write(line)
        assert run.wait() == 0
