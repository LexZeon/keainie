#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""ADR 0320，沙盒外用本机回环验停环境。参数为底座、ntdll.dll 和编好的 leave-send.exe。"""
import os
from pathlib import Path
import shutil
import socket
import subprocess
import sys
import tempfile
import time


SIZE = 8 << 20
EXPECTED = (bytes(range(251)) * (SIZE // 251 + 1))[:SIZE]


def check(mode, seconds, data):
    # 计时含启动 --stop 和收进程。慢收要在五秒上限前送完，卡住的才应等满。
    if mode in ("close", "shut"):
        return data == EXPECTED and seconds < 5
    if mode == "open":
        return seconds < 3
    if mode == "hard":
        return 0.9 <= seconds < 3
    return mode == "blocked" and 4.9 <= seconds < 8


def one(base, ntdll, exe, home, mode):
    drive = home / "drive_c"
    drive.mkdir()
    (home / "dosdevices").mkdir()
    (home / "dosdevices/c:").symlink_to("../drive_c")
    shutil.copyfile(exe, drive / "send.exe")
    env = dict(os.environ, KEAINIE_BASE_HOME=str(home), KEAINIE_HOME=str(home),
               KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1")
    with socket.socket() as listener:
        listener.setsockopt(socket.SOL_SOCKET, socket.SO_RCVBUF, 65536)
        listener.bind(("127.0.0.1", 0))
        listener.listen(1)
        listener.settimeout(12)
        port = str(listener.getsockname()[1])
        cmd = [base, "--ntdll-start", ntdll, "send.exe", port, mode]
        with subprocess.Popen(cmd, cwd=drive, env=env, stdin=subprocess.DEVNULL) as sender:
            stream, _ = listener.accept()
            with stream:
                deadline = time.monotonic() + 6
                while not (drive / "sent").exists():
                    if sender.poll() is not None or time.monotonic() > deadline:
                        raise RuntimeError(f"没等到交完整块，退出码 {sender.poll()}")
                    time.sleep(.01)
                listing = subprocess.check_output([base, "--list"], env=env, timeout=4)
                if [line.split(b"\t")[0] for line in listing.splitlines()] != [str(sender.pid).encode()]:
                    raise RuntimeError("临时环境里应当只有刚启动的发送程序")
                start = time.monotonic()
                args = [base, "--stop"] + (["1"] if mode == "hard" else [])
                with subprocess.Popen(args, env=env) as stop:
                    data = bytearray()
                    if mode in ("close", "shut"):
                        # 让叫停的先问。每 64 KiB 等一会儿，读到末尾，不能少也不能重。
                        time.sleep(.4)
                        stream.settimeout(6)
                        while part := stream.recv(65536):
                            data.extend(part)
                            if len(data) > SIZE or time.monotonic() - start > 8:
                                raise RuntimeError("收多了或没等到末尾")
                            time.sleep(.01)
                    code = stop.wait(timeout=9)
                    seconds = time.monotonic() - start
                    ended = sender.wait(timeout=2)
                print(exe.name, mode, f"{seconds:.3f} 秒", len(data) if data else "没读", code, ended)
                if code or ended != -9 or not check(mode, seconds, data):
                    raise RuntimeError(f"{mode} 的字节、退出状态或时间不对")


if __name__ == "__main__":
    paths = [Path(arg).resolve(strict=True) for arg in sys.argv[1:]]
    for case in ("close", "shut", "open", "blocked", "hard"):
        with tempfile.TemporaryDirectory(dir=Path("target-cx").resolve(), prefix="send-") as folder:
            one(*paths, Path(folder), case)
