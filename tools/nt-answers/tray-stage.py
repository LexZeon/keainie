# SPDX-License-Identifier: MIT
# ADR 0325。从仓库根目录运行。参数是底座、ntdll.dll、编好的 tray-stage.exe。
# 文档「NOTIFYICONDATAW」：0、3 传整个号，4 换成坐标和半个号。题自己有超时。
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def wait_for(path, text):
    until = time.monotonic() + 40
    while time.monotonic() < until:
        if path.exists() and text in path.read_text(errors="replace"):
            return
        if child.poll() is not None:
            break
        time.sleep(.05)
    raise AssertionError((text, log.read_text(), out.read_text() if out.exists() else ""))


def send(line):
    with commands.open("a") as stream:
        print(line, file=stream, flush=True)
    wait_for(stage / "done", commands.read_text())


home = Path(os.environ["KEAINIE_HOME"]).resolve()
base, ntdll, exe = sys.argv[1:]
for empty in [False, True]:
    stage = Path(tempfile.mkdtemp(dir=home, prefix="tray-"))
    commands, out, log = (stage / name for name in ["in", "out", "log"])
    commands.touch()
    print(stage, flush=True)
    with log.open("w") as output:
        child = subprocess.Popen(["nice", base, "--ntdll-start", ntdll, exe] + (["empty"] if empty else []),
                                 stdout=output, env=dict(os.environ, KEAINIE_BASE_HEADLESS="1",
                                                         KEAINIE_BASE_STAGE=str(stage)))
    if empty:
        wait_for(log, "empty")
        send("tray")
        assert out.read_text() == "> tray\n.\n"
    else:
        wait_for(log, "ready")
        send("tray")
        send("trayclick 2 left")
        send("quit")
        send("wait 400")
        send("quit")
        send("wait 400")
        send("trayclick 1 left")
        wait_for(log, "shown")
        send("tray")
        send("trayclick 2 double")
        wait_for(log, "v4")
        send("tray")
        send("trayclick 2 right")
        wait_for(log, "popup")
        for _ in range(50):
            send("windows")
            visible = [s.split() for s in out.read_text().splitlines() if s.startswith("window ") and s.split()[6] == "1"]
            if visible:
                break
        print(out.read_text(), flush=True)
        assert visible and int(visible[-1][3]) >= 24 and 1750 < int(visible[-1][2]) <= 1884
        send("click 10 600")
        wait_for(log, "closed 0")
        send("tray")
        send("trayclick 1 right")
    assert child.wait(timeout=10) == 0
    print(log.read_text())
    if not empty:
        text = out.read_text()
        assert 'v=0 hidden=1 image=1 tip="second"' in text and "隐藏" in text
        assert all(f'v={v} hidden=0 image=1 tip="shown"' in text for v in (3, 4))
        assert text.rsplit("> tray\n", 1)[1].count("hwnd=") == 1
        lines = log.read_text().splitlines()
        assert "popup 1884 24 front=1" in lines and "unexpected quit" not in lines
        assert [s for s in lines if s.startswith(("a ", "b "))] == (
            [f"a 002a 1234 {m} 0000" for m in ["0201", "0202"]] +
            [f"b 002a 1234 {m} 0000" for m in ["0201", "0202", "0400", "0203", "0202", "0400"]] +
            [f"b 075c 0018 {m} 002a" for m in ["0204", "0205", "007b"]] +
            [f"a 002a 1234 {m} 0000" for m in ["0204", "0205"]])
print("tray-stage OK")
