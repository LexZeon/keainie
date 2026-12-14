# SPDX-License-Identifier: MIT
"""B112（ADR 0210）：程序退出几秒后再打开，会话留 0 秒和留 30 秒比；留着的那 30 秒占多少内存、多少 CPU。

用法（python3 -I 跑）：
    reopen.py <keainie> <环境名> <Wine 的 bin 文件夹> <那个环境的前缀> <exe> <轮数> <隔几秒> <结果文件夹>

每轮两种设置交替先后：`keainie env set <环境> --linger 0 或 30`，停掉这个前缀的 wineserver（冷），
`keainie run` 一次（第一次），等「隔几秒」，再 `keainie run` 一次（再打开）。exe 带参数 `start`（bench.c 编出来的进 main 就退出）。
留 30 秒的那几轮，再打开退出 2 秒后量 20 秒：这个前缀里的进程（WINEPREFIX 是它的）合起来用了多少 CPU 时间、占多少内存。
唤醒次数没量：top 的 IDLEW 在这台机器上数不全（Codex T-219 的对照：每 50 毫秒醒一次的进程也报 0）。
最后把环境设回留 30 秒。只用测试环境，别用自己的：会停这个前缀的 wineserver 和它的后台服务。
"""
import ctypes
import os
import pathlib
import statistics
import subprocess
import sys
import time

here = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(here))
import timing  # noqa: E402

LIBC = ctypes.CDLL("/usr/lib/libc.dylib", use_errno=True)
CTL_KERN, KERN_ARGMAX, KERN_PROCARGS2 = 1, 8, 49


def procargs(pid):
    """sysctl(KERN_PROCARGS2)：可执行文件、参数、环境变量（别的用户的进程读不到，返回 None）。"""
    size = ctypes.c_size_t(1 << 18)
    buf = ctypes.create_string_buffer(size.value)
    mib = (ctypes.c_int * 3)(CTL_KERN, KERN_PROCARGS2, pid)
    if LIBC.sysctl(mib, 3, buf, ctypes.byref(size), None, 0) != 0:
        return None
    return buf.raw[: size.value]


def members(prefix):
    """环境变量里 WINEPREFIX 正好是这个前缀的进程（和 keainie 的 procs.rs 认法一样）。"""
    want = b"WINEPREFIX=" + os.fsencode(prefix)
    found = []
    listing = subprocess.run(["ps", "-axo", "pid="], capture_output=True, text=True, timeout=30).stdout
    for word in listing.split():
        pid = int(word)
        data = procargs(pid)
        if pid != os.getpid() and data and want in data.split(b"\0"):
            found.append(pid)
    return found


def cpu_seconds(text):
    """ps 的 time 列（[时:]分:秒.百分秒）。"""
    total = 0.0
    for part in text.split(":"):
        total = total * 60 + float(part)
    return total


def snapshot(pids):
    """{pid: (CPU 秒, 常驻内存 KB)}；已经退出的不在里面。"""
    if not pids:
        return {}
    out = subprocess.run(["ps", "-o", "pid=,time=,rss=", "-p", ",".join(map(str, pids))],
                         capture_output=True, text=True, timeout=30).stdout
    found = {}
    for line in out.splitlines():
        pid, cpu, rss = line.split()
        found[int(pid)] = (cpu_seconds(cpu), int(rss))
    return found


def idle_cost(prefix, seconds):
    """量 seconds 秒：(进程数, CPU 占用 %, 开始时常驻内存 MB)；中途有进程退出或新来就返回 None。"""
    pids = members(prefix)
    first = snapshot(pids)
    time.sleep(seconds)
    last = snapshot(pids)
    if not first or set(first) != set(last) or set(members(prefix)) != set(pids):
        return None
    cpu = sum(last[p][0] - first[p][0] for p in pids)
    return len(pids), cpu / seconds * 100, sum(rss for _, rss in first.values()) / 1024


def main():
    if len(sys.argv) != 9:
        print(__doc__)
        return 2
    keainie, env_name, wine_bin, prefix, exe, rounds, gap, out = sys.argv[1:]
    rounds, gap = int(rounds), float(gap)
    out = pathlib.Path(out)
    runs = out / "runs"
    runs.mkdir(parents=True, exist_ok=True)
    notes, raw, idle = [], {}, []
    env = dict(os.environ, WINEPREFIX=prefix)
    server = [str(pathlib.Path(wine_bin) / "wineserver")]
    cwd = str(pathlib.Path(exe).parent)

    def stop():
        for problem in (timing.helper(server + ["-k"], env=env, quiet_codes=(0, 1)), timing.helper(server + ["-w"], env=env)):
            if problem:
                notes.append(f"停 wineserver：{problem}")

    def linger(secs):
        problem = timing.helper([keainie, "env", "set", env_name, "--linger", str(secs)], limit=60)
        if problem:
            raise SystemExit(f"设不了留几秒：{problem}")

    def run(label):
        return timing.timed([keainie, "run", env_name, exe, "--", "start"], runs / f"{label}.txt", cwd=cwd, limit=120)

    try:
        linger(30)
        run("热身")  # 映射盘符、套设置
        for r in range(rounds):
            for secs in ((0, 30) if r % 2 == 0 else (30, 0)):
                linger(secs)
                stop()
                raw.setdefault((secs, "第一次"), []).append(run(f"留{secs}-第一次-{r + 1}"))
                time.sleep(gap)
                raw.setdefault((secs, "再打开"), []).append(run(f"留{secs}-再打开-{r + 1}"))
                if secs:
                    time.sleep(2)
                    cost = idle_cost(prefix, 20)
                    if cost is None:
                        notes.append(f"第 {r + 1} 轮量空闲时进程有进有出，不算")
                    else:
                        idle.append(cost)
    finally:
        stop()
        linger(30)
    lines = [f"# {rounds} 轮，隔 {gap:g} 秒再打开，{time.strftime('%Y-%m-%d %H:%M')}，{timing.interpreter()}，中位数（最小～最大）"]
    for (secs, which), results in sorted(raw.items()):
        ms = [result.took * 1000 for result in timing.valid(results, f"留 {secs} 秒、{which}", notes)]
        times = f"{statistics.median(ms):.0f} 毫秒（{min(ms):.0f}～{max(ms):.0f}）" if ms else "没有有效的"
        lines.append(f"留 {secs} 秒\t{which}\t{times}\t{timing.tally(results)}")
    if idle:
        counts = sorted({c for c, _, _ in idle})
        cpu = [c for _, c, _ in idle]
        mb = [m for _, _, m in idle]
        lines.append(f"留着的会话\t进程 {'、'.join(map(str, counts))} 个\tCPU {statistics.median(cpu):.2f}%（{min(cpu):.2f}～{max(cpu):.2f}）"
                     f"\t常驻内存 {statistics.median(mb):.0f} MB（{min(mb):.0f}～{max(mb):.0f}）\t量了 {len(idle)} 次、每次 20 秒")
    lines += [f"# 不算的：{note}" for note in notes]
    (out / "summary.tsv").write_text("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 0


if __name__ == "__main__":
    sys.exit(main())
