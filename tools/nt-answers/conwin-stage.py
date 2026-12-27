# SPDX-License-Identifier: MIT
# 文档「Console Screen Buffers」「ReadConsole」。用重定向的结果核对历史和剪贴板，截图留给人核对字形。
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

base, ntdll = map(lambda p: str(Path(p).resolve()), sys.argv[1:3])
stage = Path(tempfile.mkdtemp(dir=Path(os.environ["KEAINIE_HOME"]).resolve(), prefix="conwin-"))
print(stage, flush=True)
# ADR 0330。时间题两次共用新建的 C 盘，各用自己的命令、答案和日志。
if sys.argv[3:] == ["--timing"]:
    for label in ("新建", "复用"):
        print(label, "C 盘", flush=True)
        subprocess.run([sys.executable, __file__, base, ntdll, "--once", str(stage / "prefix")], check=True)
    sys.exit(0)
once = sys.argv[3:4] == ["--once"]
drive = (Path(sys.argv[4]) if once else stage / "prefix") / "drive_c"
drive.mkdir(parents=True, exist_ok=once)
commands, answers = stage / "in", stage / "out"
commands.touch()


def send(*lines):
    with commands.open("a") as stream:
        print(*lines, sep="\n", file=stream)


def until(read, seconds=8):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        log = (stage / "log").read_text(errors="replace")
        if "别的进程往这个进程放不了句柄" in log:
            raise RuntimeError(log[-1200:])
        if value := read():
            return value
        if child.poll() is not None:
            break
        time.sleep(.08)
    raise AssertionError((child.poll(), (stage / "log").read_text(errors="replace")[-1200:]))


def windows():
    return [line.split() for line in answers.read_text().splitlines()
            if line.startswith("window ") and " 1 [ConsoleWindowClass]" in line] if answers.exists() else []


def file_text(name):
    f = drive / name
    return f.read_bytes().decode("utf-16le", "replace").splitlines() if f.exists() else []


def snapshot(name):
    send("wait 300", f"shot {stage}/{name}-%p.bmp", "wait 100", "windows")
    until(lambda: list(stage.glob(f"{name}-*.bmp.*.bmp")))


def timing(start, seen, pid, lines):
    # 父进程等登记子进程的时间已含在两次登记里，不能再加一次。
    events = []
    for line in lines:
        if line.startswith("台子计时 "):
            _, who, stamp, rss, label = line.split()
            events.append((int(stamp), int(who), int(rss), label))
    view = next((who for _, who, _, label in events if label == "窗口已显示"), None)
    if view is None:
        return
    previous = start
    print("累计毫秒  本段毫秒  驻留MiB  到达步骤")
    for stamp, who, rss, label in sorted(events):
        if who not in (pid, view) or label == "接走首帧":
            continue
        role = "客户" if who == pid else "窗口"
        print(f"{(stamp-start)/1e6:8.2f}  {(stamp-previous)/1e6:8.2f}  {rss/2**20:7.2f}  {role} {label}")
        previous = stamp
    print(f"{(seen-start)/1e6:8.2f}  {(seen-previous)/1e6:8.2f}           台子读到窗口")


env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_LOGGED="1",
           KEAINIE_BASE_STAGE=str(stage), KEAINIE_BASE_HOME=str(drive.parent))
with (stage / "log").open("wb") as log:
    started = time.monotonic()
    wall = time.time_ns()
    child = subprocess.Popen(["nice", base, "--ntdll-start", ntdll, "cmd.exe", "/d", "/u"],
                             cwd=drive, env=env, stdin=subprocess.DEVNULL, stdout=log, stderr=log)
try:
    def find():
        send("windows")
        time.sleep(.15)
        return windows()

    top = until(find, 40)[-1]
    seen = time.time_ns()
    print("台子第一次见到窗口", round(1000 * (time.monotonic() - started), 2), "ms", " ".join(top))
    if once:
        until(lambda: "台子：窗口服务" in (stage / "log").read_text(errors="replace"))
    lines = (stage / "log").read_text(errors="replace").splitlines()
    timing(wall, seen, child.pid, lines)
    for line in lines:
        if line.startswith("台子：窗口服务"):
            print(line)
    if once:
        send("close " + top[1])
        print("退出", child.wait(timeout=9))
        sys.exit(0)
    send("say echo 你好", "key 0d", "wait 250", "key 26", "say >>C:\\history.txt", "key 0d",
         "wait 250", "key 26", "key 0d")
    until(lambda: file_text("history.txt") == ["你好", "你好"])
    snapshot("echo")
    # F11 让窗口最大化再恢复，两次都经过 WM_SIZE。
    before = len(windows())
    send("key 7a", "wait 400", "windows")
    until(lambda: len(windows()) > before and windows()[-1][4:6] != top[4:6])
    before = len(windows())
    send("key 7a", "wait 400", "windows")
    until(lambda: len(windows()) > before and windows()[-1][4:6] == top[4:6])
    top = windows()[-1]
    send("say cls", "key 0d", "wait 200", "say echo 你好", "key 0d")
    snapshot("select")
    # 台子单屏 96 DPI，客户区首列第三行的四格（cls 以后头一行是空的，第二行是命令）。「复制」后直接粘进下一条命令。
    x, y, width, height = map(int, top[2:6])
    # conwin 的默认 120×30。96 DPI 的竖滚动条占右边 17 像素。
    border = (width - 120 * 8 - 17) // 2
    left = x + border + 2
    row = y + height - 30 * 16 - border + 40
    send(f"move {left} {row}", f"left down {left} {row}", f"move {left+24} {row}",
         f"left up {left+24} {row}", f"rclick {left} {row}", "say echo",
         "key 20", f"rclick {left} {row}", "say >C:\\copy.txt", "key 0d")
    until(lambda: file_text("copy.txt") == ["你好"])
    send("say for /l %i in (1,1,70) do @echo scroll-%i", "key 0d", "wait 1300")
    snapshot("bottom")
    send(f"move {left} {row}", "wheel 5")
    snapshot("up")

    def shots(name):
        return {p.name.split("-", 1)[1]: p.read_bytes() for p in stage.glob(f"{name}-*.bmp.*.bmp")}

    low, high = shots("bottom"), shots("up")
    assert any(low[k] != high[k] for k in low.keys() & high.keys())
    send(f"move {left} {row}", "wheel -5")
    snapshot("back")
    back = shots("back")
    assert any(low[k] == back[k] != high[k] for k in low.keys() & high.keys() & back.keys())
    send("close " + top[1])
    print("退出", child.wait(timeout=9))
    print("conwin-stage OK")
finally:
    if child.poll() is None:
        if windows():
            send("close " + windows()[-1][1])
        try:
            child.wait(timeout=8)
        except subprocess.TimeoutExpired:
            child.terminate()
            child.wait(timeout=5)
