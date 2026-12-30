# SPDX-License-Identifier: LGPL-2.1-or-later
"""从仓库根运行 python3 -I base/tests/hangs.py <底座> <运行时>。"""
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[2]


def run(base, runtime, arch, off):
    # ADR 0355：只给底座自己的无窗口台子投键鼠，等探针报失去响应再操作。
    with tempfile.TemporaryDirectory(dir=ROOT / "target-cx") as tmp:
        home = Path(tmp)
        env = dict(os.environ, TMPDIR=tmp, KEAINIE_HOME=tmp, KEAINIE_BASE_STAGE=tmp,
                   KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1", KEAINIE_BASE_SCALE="1",
                   KEAINIE_BASE_RT=str(runtime), KEAINIE_BASE_LANG="en-US")
        env.pop("KEAINIE_BASE_HOME", None)
        env.pop("KEAINIE_BASE_BATCH", None)
        exe = home / "hangs.exe"
        subprocess.run([arch + "-w64-mingw32-gcc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-O1",
                        "-static", ROOT / "tools/nt-answers/hangs.c", "-luser32", "-o", exe], env=env, check=True)
        probe = home / "probe"
        stage = home / "out"

        def send(lines):
            with (home / "in").open("a") as f:
                print(lines, file=f)

        def windows(count):
            # 台子逐条回话，等这一轮末尾的点，不能把上一轮当成拖完的位置。
            end = time.monotonic() + 4
            while time.monotonic() < end:
                reply = stage.read_text() if stage.exists() else ""
                rounds = reply.split("> windows\n")
                if len(rounds) > count and "\n.\n" in rounds[count]:
                    return [line.split() for line in rounds[count].splitlines() if line.startswith("window ")]
                time.sleep(.02)
            raise TimeoutError(reply)

        args = [base, "--ntdll-start", runtime / "lib/wine/x86_64-windows/ntdll.dll", exe, "--interactive"]
        if off:
            args.append("--off")
        with probe.open("wb") as log, subprocess.Popen(args, env=env, cwd=home,
                stdout=log, stdin=subprocess.DEVNULL) as app:
            try:
                start = time.monotonic()
                while app.poll() is None and "abort=" not in probe.read_text():
                    if time.monotonic() - start > 32:
                        raise TimeoutError(probe.read_text())
                    time.sleep(.05)
                assert "hung slow=1 live=0" in probe.read_text(), probe.read_text()
                send("windows")
                first = windows(1)
                live = next(w for w in first if w[-1] == "drag")
                slow = next(w for w in first if w[-1] == "Paused")
                x, y, width, height = map(int, live[2:6])
                mid, top = x+width//3, y+18
                send(f"close {slow[1]}\nclick {mid} {y+height//2}\nwait 100\n"
                     f"left down {mid} {top}\nwait 100\nmove {mid+45} {top+30}\nwait 100\n"
                     f"left up {mid+45} {top+30}\nwait 200\nwindows")
                last = next(w for w in windows(2) if w[1] == live[1])
                print(arch, " ".join(live), "->", " ".join(last), flush=True)
                assert "click 1" in probe.read_text() and last[2:4] != live[2:4], stage.read_text()
                assert "awake" not in probe.read_text()
                assert app.wait(timeout=20) == 0
                output = probe.read_text()
                print(output, end="")
                assert ("slow close" in output) == off and "END" in output
            finally:
                if app.poll() is None:
                    app.kill()
                    app.wait()


if __name__ == "__main__":
    base, runtime = (Path(arg).resolve() for arg in sys.argv[1:])
    run(base, runtime, "x86_64", False)
    run(base, runtime, "i686", True)
