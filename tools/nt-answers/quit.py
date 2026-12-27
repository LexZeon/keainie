# SPDX-License-Identifier: MIT
"""macinput.sh 不开窗口时的退出题（ADR 0324）。每回只给这一个进程发命令。"""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

base, ntdll, work = (Path(arg).resolve() for arg in sys.argv[1:])
if not os.environ.get("KEAINIE_HOME"):
    raise SystemExit("用 macinput.sh 跑，给底座自己的文件夹")
expected = Path(__file__).with_name("macinput") / "expected.tsv"


def check(name, want):
    args = ["macinput.exe"] if name == "macinput" else ["quit.exe", name]
    with tempfile.TemporaryDirectory(dir=work) as stage:
        output = work / (name + ".txt")
        with output.open("w") as out:
            child = subprocess.Popen([base, "--ntdll-start", ntdll, *args], cwd=work, stdout=out,
                                     env=dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_STAGE=stage))
            try:
                ready = "MacInput/origin" if name == "macinput" else "ready"
                for _ in range(1000):
                    if child.poll() is not None:
                        raise SystemExit(f"{name} 提前退出 {child.returncode}")
                    if ready in output.read_text():
                        break
                    time.sleep(.02)
                else:
                    raise SystemExit(f"{name} 没开起来")
                with (Path(stage) / "in").open("a") as commands:
                    if name == "macinput":
                        print("windows", file=commands, flush=True)
                        for _ in range(100):
                            windows = Path(stage) / "out"
                            if windows.exists() and "Keainie Mac input" in windows.read_text():
                                break
                            time.sleep(.02)
                        else:
                            raise SystemExit("没找到输入题的窗口")
                        hwnd = next(s.split()[1] for s in windows.read_text().splitlines() if "Keainie Mac input" in s)
                        print(f"close {hwnd}\nwait 200\nquit\nwait 500", file=commands)
                    print("quit", file=commands)
                code = child.wait(timeout=5)
            finally:
                if child.poll() is None:
                    child.kill()
                    child.wait()
        got = output.read_text().splitlines()
        if name == "macinput":
            # 头 63 步没跑，不比序号、键盘和光标状态。
            got = [s.split("\t")[1] for s in got if not s.startswith(("MacInput/origin", "MacInput/state"))]
        print(f"{name}  {code}  {' / '.join(got)}", flush=True)
        if code or got != want:
            raise SystemExit(f"{name} 应为 {want}")


tail = expected.read_text().split("MacInput/64\t")[1].split("EXIT\t")[0]
check("macinput", [s.split("\t")[-1] for s in tail.splitlines() if not s.startswith("MacInput/state")])
main = ["ready", "main SC_CLOSE", "main close"]
for case in ("ordinary", "refuse", "crash"):
    check(case, main)
check("tray", main + ["main query 1", "main end 1", "main close"])
check("cancel", main + ["answer 2", "visible"])
check("discard", main + ["answer 7"])
check("background", main + ["answer 7", "hidden"])
other = ["ready", "other SC_CLOSE", "other close"]
check("two", other + main[1:])
check("modal", other)
