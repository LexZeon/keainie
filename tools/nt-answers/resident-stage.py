# SPDX-License-Identifier: MIT
# ADR 0328。参数依次是底座、ntdll.dll、编好的题。题自己也有超时。
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def wait_for(path, word):
    until = time.monotonic() + 5
    while time.monotonic() < until:
        if path.exists() and word in path.read_text(errors="replace"):
            return
        if child.poll() is not None:
            break
        time.sleep(.02)
    raise AssertionError((word, log.read_text(), out.read_text() if out.exists() else ""))


def send(line):
    with commands.open("a") as stream:
        print(line, file=stream)
    wait_for(stage / "done", commands.read_text())


base, ntdll, exe = sys.argv[1:]
stage = Path(tempfile.mkdtemp(dir=os.environ["KEAINIE_HOME"], prefix="resident-"))
commands, out, log = (stage / name for name in ["in", "out", "log"])
commands.touch()
events = "events" in Path(exe).name
with log.open("w") as stream:
    child = subprocess.Popen(["nice", base, "--ntdll-start", ntdll, exe] + ([] if events else ["stage"]), stdout=stream,
                             env=dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_STAGE=str(stage)))
if events:
    assert child.wait(timeout=5) == 0
    print(log.read_text())
    assert log.read_text().splitlines() == [
        "Listen/hooks\t1 1 1", "Listen/order\tAaBbCcDdEeFfGgHhIiJjKk own=0 bad=0",
        "Listen/window\t79f", "Listen/child\t0", "END"]
else:
    wait_for(log, "ready")
if "balloon" in Path(exe).name:
    send("tray")
    send("trayballoon 1 click")
    wait_for(log, "second")
    send("tray")
    send("trayballoon 1 timeout")
    wait_for(log, "cleared")
    send("tray")
    send("trayballoon 1 click")
    assert child.wait(timeout=5) == 0
    print(log.read_text(), out.read_text())
    lines = [s for s in out.read_text().splitlines() if s.startswith("tray ")]
    assert len(lines) == 3
    assert 'title="Title" text="one" flags=12 realtime=false' in lines[0]
    assert 'title="Title" text="two" flags=14 realtime=true custom=true' in lines[1]
    assert 'title="" text=""' in lines[2]
    assert [s for s in log.read_text().splitlines() if s.startswith("Bubble/event")] == [
        f"Bubble/event\t{msg} 002a" for msg in ("0402", "0405", "0402", "0404")]
elif not events:
    send("hotkey 3 78")
    assert child.wait(timeout=5) == 0
    print(log.read_text())
    assert log.read_text().splitlines() == [
        "Hot/window\t1 1", "Hot/thread\t1 1", "Hot/first\t1", "Hot/child\t0 1409 1",
        "Hot/after\t1", "ready", "Hot/hit\t3 0003 0078", "Hot/remove\t1 1", "END"]
print("resident-stage OK")
