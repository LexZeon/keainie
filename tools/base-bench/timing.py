# SPDX-License-Identifier: MIT
"""tools/base-bench 几个脚本共用的：开程序、计时、跑辅助命令（ADR 0207）。

- 等程序退出用阻塞的 wait()，放在一个线程里，主线程按时限等这个线程。
  Python 3.9 的 subprocess.run(timeout=…) 不接管道时是「查一下、睡一会儿」地等，睡的间隔翻倍到 50 毫秒，
  程序退出后平均要多约 30 毫秒才发现（Codex T-215 实测；ADR 0204、0206 的启动时间因此偏大）。
- 超时就杀掉这个程序（只杀这里开的这一个），这一次记无效。
- 输出写进每次单独的文件，不接管道（Wine 第一次跑会起后台服务，它们拿着管道不放，ADR 0204）。
- 辅助命令（wineserver -k、-w 这些）各有自己的时限，出错不往外抛，记下来。
- 不算的那次不进中位数，但每一边都写「失败几次 / 共几次」（tally）。

python3 -I timing.py --self-test 自查。
"""
import pathlib
import platform
import subprocess
import sys
import threading
import time


def interpreter():
    """记进每份结果：等法和解释器版本有关（T-215）"""
    return f"Python {platform.python_version()}（{sys.executable}）"


class Run:
    """一次运行：took 是秒（超时是 None），code 是退出码（超时是 None），text 是它的输出"""

    def __init__(self, took, code, text, problem):
        self.took = took
        self.code = code
        self.text = text
        self.problem = problem  # None 是有效；否则是为什么不算


def timed(command, output, *, env=None, cwd=None, limit=300.0, want_end=False):
    """开 command，输出写进 output，等它退出，返回 Run。

    want_end：输出里要有一行 END\\tok 才算有效（bench.exe 整套跑完的标记）。
    """
    output = pathlib.Path(output)
    finished = {}
    with open(output, "wb") as sink:
        start = time.perf_counter()
        child = subprocess.Popen(command, env=env, cwd=cwd, stdin=subprocess.DEVNULL, stdout=sink,
                                 stderr=subprocess.DEVNULL)

        def wait():
            code = child.wait()
            finished["at"] = time.perf_counter()
            finished["code"] = code

        waiter = threading.Thread(target=wait, daemon=True)
        waiter.start()
        waiter.join(limit)
        if waiter.is_alive():
            child.kill()
            waiter.join(30)
            return Run(None, None, read(output), f"超过 {limit:.0f} 秒没退出，杀掉了")
    took = finished["at"] - start
    code = finished["code"]
    text = read(output)
    problem = None
    if code != 0:
        problem = f"退出码 {code}"
    elif want_end and "END\tok" not in text.splitlines():
        problem = "输出里没有 END"
    return Run(took, code, text, problem)


def read(path):
    return pathlib.Path(path).read_bytes().decode("utf-8", "replace").replace("\r", "")


def helper(command, *, env=None, limit=30.0, quiet_codes=(0,)):
    """跑辅助命令，最多等 limit 秒（超时 subprocess.run 会杀掉它）。成了返回 None，不成返回一句话，不抛异常"""
    try:
        done = subprocess.run(command, env=env, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL, timeout=limit)
    except subprocess.TimeoutExpired:
        return f"{' '.join(command[-2:])}：超过 {limit:.0f} 秒"
    except OSError as error:
        return f"{' '.join(command[-2:])}：开不了（{error.strerror}）"
    if done.returncode not in quiet_codes:
        return f"{' '.join(command[-2:])}：退出码 {done.returncode}"
    return None


def compile_bench(source, exe):
    """编 bench.exe，最多 10 分钟"""
    subprocess.run(
        ["x86_64-w64-mingw32-gcc", "-O2", "-Wall", "-Wextra", "-Wno-cast-function-type", "-o", str(exe),
         str(source), "-ladvapi32"],
        check=True, timeout=600,
    )


def tally(runs):
    """「失败几次 / 共几次」：哪边更容易卡死、超时，本身要比，不能只看中位数（顾问，ADR 0207）"""
    return f"失败 {sum(r.problem is not None for r in runs)} / 共 {len(runs)}"


def valid(runs, label, notes):
    """挑出有效的，无效的记进 notes（不进中位数）"""
    good = [r for r in runs if r.problem is None]
    bad = [r.problem for r in runs if r.problem is not None]
    if bad:
        notes.append(f"{label}：{len(bad)} 次不算（{'；'.join(dict.fromkeys(bad))}）")
    return good


def self_test():
    import tempfile

    with tempfile.TemporaryDirectory() as folder:
        out = pathlib.Path(folder) / "out.txt"
        # 1. 正常退出：睡 0.05 秒的程序，量到的不该比它多出 20 毫秒以上（旧等法平均多约 30）
        extra = []
        for _ in range(5):
            run = timed(["/bin/sleep", "0.05"], out)
            assert run.problem is None, run.problem
            extra.append(run.took - 0.05)
        assert min(extra) < 0.02, f"多出 {min(extra) * 1000:.1f} 毫秒"
        # 2. 退出码不是 0 的不算
        assert timed(["/usr/bin/false"], out).problem == "退出码 1"
        # 3. 要 END 时没有 END 的不算，有的算
        assert timed(["/bin/echo", "x"], out, want_end=True).problem == "输出里没有 END"
        assert timed(["/usr/bin/printf", "a\\tb\\nEND\\tok\\n"], out, want_end=True).problem is None
        # 4. 超时的杀掉、不算；次数里看得到
        run = timed(["/bin/sleep", "30"], out, limit=0.3)
        assert run.took is None and run.problem.startswith("超过"), run.problem
        ok = timed(["/usr/bin/true"], out)
        notes = []
        assert tally([run, ok, ok]) == "失败 1 / 共 3"
        assert len(valid([run, ok], "样本", notes)) == 1 and notes == ["样本：1 次不算（" + run.problem + "）"]
        # 5. 辅助命令开不了、超时、退出码不对都只返回一句话
        assert "开不了" in helper([str(pathlib.Path(folder) / "没有这个程序")])
        assert "超过" in helper(["/bin/sleep", "30"], limit=0.3)
        assert "退出码 1" in helper(["/usr/bin/false"])
        assert helper(["/usr/bin/false"], quiet_codes=(0, 1)) is None
        assert helper(["/usr/bin/true"]) is None
    print(f"自查通过（{interpreter()}；正常退出多出 {min(extra) * 1000:.1f}～{max(extra) * 1000:.1f} 毫秒）")


if __name__ == "__main__":
    if sys.argv[1:] == ["--self-test"]:
        self_test()
    else:
        print(__doc__)
