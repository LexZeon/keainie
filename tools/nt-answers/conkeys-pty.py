# SPDX-License-Identifier: MIT
# conkeys.c 和文档「ReadConsoleInput」「SetConsoleMode」。只对自己开的假终端和子进程操作。
import argparse
import atexit
import fcntl
import os
from pathlib import Path
import select
import shutil
import signal
import socket
import statistics
import struct
import subprocess
import tempfile
import termios
import time

parser = argparse.ArgumentParser()
parser.add_argument("base", type=Path)
parser.add_argument("ntdll", type=Path)
parser.add_argument("probe", type=Path)
parser.add_argument("--before", type=Path)
parser.add_argument("--guard-only", action="store_true")
args = parser.parse_args()
base, nt, exe = (x.resolve() for x in (args.base, args.ntdll, args.probe))
# 里面有从系统字体夹拷来的字体：不放在仓库里，跑完就删
root = Path(tempfile.mkdtemp(prefix="ck-")).resolve()


@atexit.register
def clean():
    subprocess.run(["chmod", "-R", "u+w", root], check=False)
    shutil.rmtree(root, ignore_errors=True)


drive = root / "drive_c"
drive.mkdir()
print(root, flush=True)
env = dict(os.environ, KEAINIE_HOME=str(root), KEAINIE_BASE_HOME=str(root), TMPDIR=str(root),
           KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_LOGGED="0", KEAINIE_BASE_LANG="en-US")
cmd = nt.with_name("cmd.exe")


def resize(fd, cols, rows):
    fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", rows, cols, 0, 0))


def check(log):
    if "别的进程往这个进程放不了句柄".encode() in log:
        raise SystemExit(log.decode(errors="replace"))


def run(program, *params, host=base, action="", home=root):
    work = home / "drive_c"
    work.mkdir(parents=True, exist_ok=True)
    settings = dict(env, KEAINIE_HOME=str(home), KEAINIE_BASE_HOME=str(home))
    master, slave = os.openpty()
    resize(slave, 100, 30)
    old = termios.tcgetattr(slave)
    screen, log = bytearray(), bytearray()
    start = time.monotonic()
    p = subprocess.Popen([host, "--ntdll-start", nt, program, *params], cwd=work, env=settings,
                         stdin=slave, stdout=slave, stderr=subprocess.PIPE)
    pid = p.pid

    def raw():
        return not termios.tcgetattr(slave)[3] & (termios.ECHO | termios.ICANON)

    def until(done):
        while not done():
            if time.monotonic() - start > 35:
                raise TimeoutError((screen[-300:], log[-500:]))
            for fd in select.select([master, p.stderr.fileno()], [], [], .01)[0]:
                chunk = os.read(fd, 65536)
                if fd == master:
                    screen.extend(chunk)
                else:
                    log.extend(chunk)
                    check(log)
            if p.poll() is not None and not done():
                raise RuntimeError((p.returncode, screen[-300:], log[-500:]))

    try:
        if action:
            until(raw)
            if action == "cmd":
                os.write(master, b"title cw3cmd\rcls\recho CW3-OK\rexit\r")
            elif action == "interrupt":
                os.write(master, b"\x03")
            elif action == "abrupt":
                os.kill(pid, signal.SIGKILL)
            else:
                if action == "resume":
                    os.kill(pid, signal.SIGTSTP)
                    until(lambda: os.waitpid(pid, os.WNOHANG | os.WUNTRACED)[0] == pid)
                    assert termios.tcgetattr(slave) == old
                    os.kill(pid, signal.SIGCONT)
                    until(raw)
                os.write(master, b"\x1b[A")
                until(lambda: log.count("记录".encode()) >= 2 and raw())
                resize(slave, 97, 31)
                until(lambda: "等字".encode() in log and raw())
                os.write(master, b"z")
        until(lambda: p.poll() is not None)
        while select.select([master], [], [], 0)[0]:
            screen.extend(os.read(master, 65536))
        log.extend(p.stderr.read())
        check(log)
        elapsed = time.monotonic() - start
        for _ in range(100):
            if termios.tcgetattr(slave) == old:
                break
            time.sleep(.01)
        assert termios.tcgetattr(slave) == old, "终端模式没有还原"
        if action in ("interrupt", "abrupt"):
            assert p.returncode != 0
        else:
            assert p.returncode == 0, log[-500:]
        if action in ("keys", "resume"):
            assert b"\x1b]0;cw3" in screen and b"\x1b[3;5H" in screen
            for word in ("100×30", "按下1 键38", "按下0 键38", "97×31", "字122"):
                assert word.encode() in log, log
        if action == "cmd":
            assert b"\x1b]0;cw3cmd" in screen and b"\x1b[2J" in screen and screen.count(b"CW3-OK") >= 2, screen[-500:]
        return elapsed * 1000, screen
    finally:
        if p.poll() is None:
            os.kill(pid, signal.SIGKILL)
            p.wait()
        p.stderr.close()
        os.close(master)
        os.close(slave)


# man termios：客户正常交还和客户突然断线都得恢复整个结构。
def guard_test():
    master, slave = os.openpty()
    saved = termios.tcgetattr(slave)
    try:
        for how in ("release", "disconnect"):
            client, child = socket.socketpair()
            with subprocess.Popen([base, "--tty-guard"], cwd=drive, env=env,
                                  stdin=child, stdout=slave, start_new_session=True) as p, client, child:
                child.close()
                client.settimeout(5)
                client.sendall(b"\x01")
                assert client.recv(1) == b"\x01"
                assert not termios.tcgetattr(slave)[3] & (termios.ECHO | termios.ICANON)
                os.write(master, b"z")
                assert select.select([slave], [], [], 2)[0] and os.read(slave, 1) == b"z"
                if how == "release":
                    client.sendall(b"\0")
                    assert client.recv(1) == b"\0"
                client.close()
                assert p.wait(5) == 0
                assert termios.tcgetattr(slave) == saved
                print(how, "终端模式已还原")
    finally:
        os.close(slave)
        os.close(master)


guard_test()
if args.guard_only:
    raise SystemExit(0)

if args.before:
    for when, host in (("改前", args.before.resolve()), ("改后", base)):
        ms, _ = run(exe, "empty", host=host, home=root / when)
        print(when, "新 C 盘首次启动（毫秒）", ms, flush=True)

for case in ("keys", "resume", "interrupt", "abrupt", "cmd"):
    if case == "cmd":
        run(cmd, "/d", action=case)
    else:
        run(exe, "keys", action=case)
    print(case, "通过")
master, slave = os.openpty()
try:
    for file in (False, True):
        for redirected in (False, True):
            with (root / "bytes").open("wb") as out:
                result = subprocess.run([base, "--ntdll-start", nt, exe, "bytes"], env=env, cwd=drive,
                                        stdin=subprocess.PIPE if redirected else slave,
                                        stdout=out if file else subprocess.PIPE,
                                        stderr=subprocess.PIPE, timeout=30)
            check(result.stderr)
            assert result.returncode == 0
            assert ((root / "bytes").read_bytes() if file else result.stdout) == b"\0\r\n\033[A\xff"
finally:
    os.close(slave)
    os.close(master)
print("管道和文件逐字节相同")
if args.before:
    folder = drive / "many"
    folder.mkdir()
    for number in range(10000):
        (folder / f"entry{number:05d}.txt").touch()
    hosts = (args.before.resolve(), base)
    for title, command in (("空程序", [exe, "empty"]), ("一万行", [cmd, "/d", "/c", "dir /s /b many"])):
        samples = [[], []]
        for n in range(11):
            for side in (n % 2, 1 - n % 2):
                ms, data = run(*command, host=hosts[side])
                if title == "一万行":
                    assert data.count(b".txt") == 10000
                samples[side].append(ms)
        print(title, "改前和改后中位数（毫秒）", *map(statistics.median, samples))
