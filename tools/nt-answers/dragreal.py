# SPDX-License-Identifier: MIT
# 配 dragreal.c。文档「DoDragDrop」：真实的鼠标按下、移到目标、松开交给台子，拖放循环交给程序。
import difflib
import os
from pathlib import Path
import subprocess
import sys
import tempfile

base, ntdll, exe = sys.argv[1:4]
threads_only = sys.argv[-1] == "--thread"
groups = ("thread",) if threads_only else ("thread", "process")
mode = "--stage-thread" if threads_only else "--stage"
home = Path(os.environ["KEAINIE_HOME"]).resolve()
stage = Path(tempfile.mkdtemp(dir=home, prefix="drag-"))
commands = stage / "in"
commands.touch()
env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_STAGE=str(stage))
with subprocess.Popen(["nice", base, "--ntdll-start", ntdll, exe, mode],
                      env=env, stdout=subprocess.PIPE, text=True) as child:
    answers = []
    for line in child.stdout:
        if not line.startswith("@"):
            answers.append(line.rstrip("\r\n"))
            print(line, end="", flush=True)
            continue
        cmd, x, y, *args = line.split()
        moves = []
        if cmd == "@down":
            moves.append(f"move {x} {y}")
            if args[0] != "0":
                moves.append(f"key {args[0]} down")
            moves.append(f"left down {x} {y}")
        elif cmd == "@move":
            moves.append(f"move {x} {y}")
        elif cmd == "@up":
            moves.append("key 1b down" if args[0] == "1" else f"left up {x} {y}")
        elif cmd == "@clean":
            if args[1] == "1":
                moves += ["key 1b up", f"left up {x} {y}"]
            if args[0] != "0":
                moves.append(f"key {args[0]} up")
        if moves:
            with commands.open("a") as stream:
                print(*moves, sep="\n", file=stream)
    assert child.wait(timeout=5) == 0 and answers[-1] == "END"
    assert sum(line.startswith("Result ") for line in answers) == 16 * len(groups)
    assert not any("missing" in line or "overflow" in line for line in answers)
    for group in groups:
        assert f"{group}/ole hit=ole" in answers and f"{group}/parent hit=child" in answers
    assert "Drop ole keys=0 pt=120,130 effect=7->1 files=2" in answers[:answers.index("thread/wm hit=wm")]
    assert "Query cancel keys=1 escape=1" in answers

# 真机原文或答案机加过前缀的原文，除换行和前缀外逐字比。
if len(sys.argv) > 4 and sys.argv[4] != "--thread":
    expected = [s.removeprefix("答 ") for s in Path(sys.argv[4]).read_text(encoding="utf-8-sig").splitlines()]
    if threads_only:
        expected = expected[:expected.index("process/ole hit=ole")] + ["END"]
    diff = list(difflib.unified_diff(expected, answers, fromfile="Windows", tofile="base", lineterm=""))
    if diff:
        print(*diff, sep="\n", file=sys.stderr)
        sys.exit(1)
