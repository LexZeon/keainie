# SPDX-License-Identifier: MIT
"""照 ADR 0298 用原生 Python 读公开的 proc_pid_rusage。用法见 docs/research/idle.md。"""
import ctypes
import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time

spec = importlib.util.spec_from_file_location("usage", Path(__file__).resolve().parents[2] / "base-perf/rusage.py")
usage = importlib.util.module_from_spec(spec)
spec.loader.exec_module(usage)
tb = usage.Timebase()
if usage.libc.mach_timebase_info(ctypes.byref(tb)) or not tb.denom:
    sys.exit("读不到 mach_timebase_info")

cases = "window twenty threads msg10 msg1000 sleep fine timer15 timer1000 child socket pipe audio tray pair ten filtered unlisten"


def sample(pids):
    rows = [usage.snapshot(pid) for pid in pids]
    if not all(rows):
        raise RuntimeError("读不到 proc_pid_rusage")
    return [sum(row[key] for row in rows) for key in ("user_time", "system_time", "pkg_idle_wkups", "interrupt_wkups")]


def measure(case, folder, command):
    # 底座子进程自己报号（cli.rs），原生子进程由父亲报号。只量这一组。
    path = Path(tempfile.mkdtemp(dir=folder, prefix=case + "-"))
    env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_HOME=str(folder), KEAINIE_BASE_TEST_PIDS=str(path))
    jobs = []
    count = 10 if case == "ten" else 1
    with (path / "out").open("wb") as out, (path / "err").open("wb") as err:
        try:
            for _ in range(count):
                jobs.append(subprocess.Popen([*command, "window" if count == 10 else case],
                                             env=env, cwd=path, stdout=out, stderr=err))
            end = time.monotonic() + 15
            expected = 2 if case in ("pair", "child") else count
            while time.monotonic() < end:
                data = (path / "out").read_bytes().splitlines()
                if data.count(b"ready") >= expected:
                    break
                if any(p.poll() is not None for p in jobs):
                    raise RuntimeError(f"没准备好，见 {path / 'err'}")
                time.sleep(0.05)
            else:
                raise RuntimeError("启动超时")
            pids = {p.pid for p in jobs}
            if case in ("pair", "child"):
                pids.update(int(f.name) for f in path.iterdir() if f.name.isdecimal())
            pids.update(int(line.split()[1]) for line in data if line.startswith(b"child "))
            if len(pids) != expected:
                raise RuntimeError(f"进程数 {len(pids)}，预期 {expected}")
            time.sleep(.5)
            before = sample(pids)
            start = time.monotonic()
            time.sleep(10)
            after = sample(pids)
            elapsed = time.monotonic() - start
            u, s, idle, irq = [b-a for a, b in zip(before, after)]
            for p in jobs:
                if p.wait(timeout=8):
                    raise RuntimeError(f"退出码 {p.returncode}")
            extra = " ".join(x for x in (path / "out").read_text().splitlines() if x.startswith(("calls", "timers")))
            cpu = (u + s) * tb.numer / tb.denom / 1e6
            print(f"{case} {elapsed:.3f} {cpu:.3f} {idle} {irq} {extra}".rstrip(), flush=True)
            # 量旧版时也要能打完原数。单独打开看守，发现空转或还有 250 毫秒一次的轮询就报错。
            if os.getenv("IDLE_CHECK") == "1":
                if case == "filtered" and cpu > 100:
                    raise RuntimeError("只等键盘时仍在空转")
                if case == "unlisten" and max(idle, irq) > 10:
                    raise RuntimeError("取消监听后仍在轮询")
        finally:
            for p in jobs:
                if p.poll() is None:
                    p.kill()
                    p.wait()


if __name__ == "__main__":
    # 第一个参数是产物目录，后面是原生程序，或者底座、--ntdll-start、ntdll、Windows 程序。
    root = Path(sys.argv[1]).resolve()
    failed = False
    for case in os.getenv("IDLE_CASES", cases).split():
        try:
            measure(case, root, sys.argv[2:])
        except (OSError, RuntimeError, subprocess.TimeoutExpired) as error:
            print(case, error, flush=True)
            failed = True
    sys.exit(int(failed))
