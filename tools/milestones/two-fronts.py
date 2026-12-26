#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""两个 Windows 程序的真窗口：切来切去打字，前台跟着换、按键送对；关掉一个，前台给另一个。

  x86_64-w64-mingw32-gcc -O1 -static -o edits.exe two-fronts.c -luser32 -lgdi32
  clang -fobjc-arc -O2 -o hand two-fronts-hand.m -framework AppKit -framework ApplicationServices
  two-fronts.py <keainie-base> <运行时> <edits.exe> <hand> <KEAINIE_HOME>

会开窗口、从系统入口发键盘鼠标，没人用电脑的时候才跑（KEAINIE_BASE_SHOW_ON=1：有副屏放副屏）。每一样打「对」「错」。"""
import os, subprocess, sys, tempfile, time

base, rt, exe, hand, home = sys.argv[1:6]
KEYS = dict(zip("abcdefghijklmnopqrstuvwxyz", [0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6]))
F2, F3, F4, F6 = 120, 99, 118, 97
env = dict(os.environ, KEAINIE_BASE_SHOW_ON="1", KEAINIE_BASE_LANG="en-US", KEAINIE_BASE_RT=rt, KEAINIE_HOME=home)
env.pop("KEAINIE_BASE_HEADLESS", None)
log = tempfile.NamedTemporaryFile("w+", suffix=".txt", dir=home, delete=False)
run = subprocess.Popen([base, "--ntdll-start", rt + "/lib/wine/x86_64-windows/ntdll.dll", exe], env=env, stdout=log, stderr=subprocess.STDOUT, cwd=home)
bad = 0


def lines():
    return [l.strip() for l in open(log.name, errors="replace")]


def do(*a):
    r = subprocess.run([hand, *map(str, a)], capture_output=True, text=True, timeout=30)
    if r.returncode:
        print("停下：", r.stdout.strip())
        stop(2)
    return r.stdout.strip()


def stop(code):
    # 自己开的都收掉：run 是 P，C 是它开的，P 没了 C 还在。命令行里没有这个 exe 的不是自己开的（进程号给了别人）
    for pid in {run.pid, *pids.values()}:
        said = subprocess.run(["ps", "-o", "command=", "-p", str(pid)], capture_output=True, text=True).stdout
        if os.path.basename(exe) in said:
            os.kill(pid, 15)
    print("\n".join("    " + l for l in lines()[:60]) if code else "")
    sys.exit(code)


def text(who):
    said = [l for l in lines() if l.startswith(who + " front=")]
    return said[-1].split("text=", 1)[1] if said else None


def sees(who):
    said = [l for l in lines() if l.startswith(who + " front=")]
    return said[-1].split("front=")[1][0] if said else None


def wait(what, test, most=3.0):
    global bad
    start = time.time()
    while time.time() - start < most:
        if test():
            print(f"对 {what}（{int((time.time() - start) * 1000)} 毫秒）", flush=True)
            return
        time.sleep(0.02)
    bad += 1
    print(f"错 {what}：最前面是 {names.get(int(do('front')), '别的程序')}，P={text('P')!r} C={text('C')!r}，P 看前台是 {sees('P')}，C 看是 {sees('C')}", flush=True)


def in_front(who):
    return lambda: int(do("front")) == pids[who] and all(sees(w) == who for w in pids if w not in gone)


def keys(word):
    do("key", ",".join(map(str, pids.values())), *(k if isinstance(k, int) else KEYS[k] for k in word))


def opened(count):
    """等第 count 个进程说它的进程号，记下现在的 P、C"""
    start = time.time()
    while time.time() - start < 40:
        said = [l for l in lines() if " pid=" in l]
        if len(said) >= count:
            pids.update({l[0]: int(l.split("pid=")[1]) // 4 for l in said})
            names.update({pid: who for who, pid in pids.items()})
            return
        time.sleep(0.05)
    print("没开起来")
    stop(1)


names, pids, gone = {}, {}, set()
opened(2)
back = do("cursor").split()
try:
    wait("后开的 C 在前面", in_front("C"))
    keys("abc")
    wait("打的字进了 C", lambda: (text("P"), text("C")) == ("", "abc"))
    keys([F2])
    wait("C 把前台给 P", in_front("P"))
    keys("def")
    wait("打的字进了 P", lambda: (text("P"), text("C")) == ("def", "abc"))
    do("click", pids["C"], "title")
    wait("点 C 的标题栏，C 到前面", in_front("C"))
    keys("ghi")
    wait("打的字进了 C", lambda: (text("P"), text("C")) == ("def", "abcghi"))
    do("click", pids["P"], "client")
    wait("点 P 里面，P 到前面", in_front("P"))
    keys("j")
    wait("打的字进了 P", lambda: sorted(text("P")) == list("defj") and text("C") == "abcghi")
    # 不等 Mac 跟上，换了马上打：一个字给一边
    p, c = sorted(text("P")), text("C")
    for i in range(10):
        keys([F2, "x" if i % 2 == 0 else "y"])
    wait("来回换十回，每回换完马上打一个字，都进了该进的那边", lambda: (sorted(text("P")), text("C")) == (sorted(p + ["y"] * 5), c + "x" * 5))
    wait("最后停在 P", in_front("P"))
    keys([F2])
    wait("再给 C", in_front("C"))
    gone.add("C")
    keys([F3])
    wait("C 关了，前台给 P", in_front("P"))
    p = sorted(text("P"))
    keys("k")
    wait("打的字进了 P", lambda: sorted(text("P")) == sorted(p + ["k"]))
    for count, (how, end) in enumerate([("直接退了", lambda: keys([F4])), ("被 kill -9", lambda: os.kill(pids["C"], 9))], 3):
        keys([F6])
        opened(count)
        gone.clear()
        wait("P 新开的 C 在前面", in_front("C"))
        keys("abc")
        wait("打的字进了 C", lambda: text("C") == "abc")
        gone.add("C")
        end()
        wait(f"C {how}，前台给 P", in_front("P"))
        p = sorted(text("P"))
        keys("m")
        wait("打的字进了 P", lambda: sorted(text("P")) == sorted(p + ["m"]))
    gone.add("P")
    keys([F3])
    wait("P 也关了，程序退了", lambda: run.poll() is not None, 5)
finally:
    subprocess.run([hand, "warp", *back])
print("都对" if not bad else f"{bad} 处不对")
stop(1 if bad else 0)
