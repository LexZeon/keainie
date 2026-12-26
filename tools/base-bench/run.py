#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""同一个 bench.exe 交替经新底座、经 Keainie Wine 各跑几轮，记每次调用多少纳秒、冷启动到退出多久（ADR 0203）。

用法（python3 -I 跑）：
  tools/base-bench/run.py <keainie-base> <底座用的 ntdll.dll> <Wine 的 bin 文件夹> <Wine 前缀> <轮数> <结果文件夹>

- 每轮两边都跑，先后每轮对调，抵消电脑忽快忽慢；每种调用取各轮的中位数。
- Wine 照 Keainie 默认的设置跑（WINEMSYNC=1、WINEDEBUG=-all,err+all）。
- 冷启动是 `bench.exe start`（进 main 就退出）从开进程到进程退出的时间，三种：
  底座；Wine、wineserver 已经在跑（程序第二次以后打开）；Wine、wineserver 没在跑（第一次打开）。
  Wine 的前缀要是测试专用的：没在跑那种每次先用 `wineserver -k` 停掉这个前缀的 wineserver。
- 电脑要空着，不和别的测试同时跑。
- 等程序退出、无效的不算、辅助命令的时限都在 timing.py（ADR 0207）：退出码不是 0、整套跑完没有 END 的那次不进中位数，
  在结果里单列。
"""
import os
import pathlib
import statistics
import subprocess
import sys
import time

here = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(here))
import timing  # noqa: E402


def main():
    if len(sys.argv) != 7:
        print(__doc__)
        return 2
    base, ntdll, wine_bin, prefix, rounds, out = sys.argv[1:]
    rounds = int(rounds)
    out = pathlib.Path(out)
    out.mkdir(parents=True, exist_ok=True)
    exe = out / "bench.exe"
    timing.compile_bench(here / "bench.c", exe)
    runs = out / "runs"
    runs.mkdir(exist_ok=True)
    notes = []
    # KEAINIE_BENCH_NO_UNKNOWN：Wine 那一边跳过「编号不存在的调用」（Wine 的分派函数那样进去回不来，ADR 0240）
    wine_env = dict(os.environ, WINEPREFIX=prefix, WINEMSYNC="1", WINEDEBUG="-all,err+all", KEAINIE_BENCH_NO_UNKNOWN="1")
    wine = [str(pathlib.Path(wine_bin) / "wine"), str(exe)]
    wineserver = [str(pathlib.Path(wine_bin) / "wineserver")]
    sides = {
        "底座": ([base, "--ntdll-start", ntdll, str(exe)], dict(os.environ, KEAINIE_HOME=str((out / "home").resolve()))),
        "Wine": (wine, wine_env),
    }

    def run(side, label, *args):
        # 每次的输出写进自己的文件：Wine 起的后台服务可能还拿着上一次的写端
        command, env = sides[side]
        return timing.timed(command + list(args), runs / f"{label}.txt", env=env, cwd=out, want_end=not args)

    def stop():
        # -k 只停这个前缀的 wineserver 和它起的后台服务（都是这里起的）；没在跑时 -k 退出码是 1，不算错。
        # -w 等 wineserver 真退出
        for problem in (timing.helper(wineserver + ["-k"], env=wine_env, quiet_codes=(0, 1)),
                        timing.helper(wineserver + ["-w"], env=wine_env)):
            if problem:
                notes.append(f"停 wineserver：{problem}")

    # wineserver -p 一直跑在前台，不等它返回；整个跑完用 -k 停掉。
    # 中途出错（比如哪一次卡住超时）也要停
    server = subprocess.Popen(wineserver + ["-p"], env=wine_env, stdin=subprocess.DEVNULL)
    calls = {side: {} for side in sides}
    starts = {"底座": [], "Wine（wineserver 在跑）": [], "Wine（wineserver 没在跑）": []}
    full_tally = {}
    start_tally = {}
    try:
        time.sleep(1)
        # 先各跑一次热身（Rosetta 翻译缓存、文件缓存），不算
        for side in sides:
            run(side, f"热身-{side}", "start")

        full = {side: [] for side in sides}
        for r in range(rounds):
            order = list(sides) if r % 2 == 0 else list(reversed(sides))
            for side in order:
                full[side].append(run(side, f"{side}-{r + 1}"))
        for side in sides:
            full_tally[side] = timing.tally(full[side])
            for result in timing.valid(full[side], f"{side}整套", notes):
                for line in result.text.splitlines():
                    parts = line.split("\t")
                    if len(parts) == 3 and parts[0] != "END":
                        calls[side].setdefault(parts[0], []).append(parts[1])

        raw = {name: [] for name in starts}
        for r in range(rounds):
            raw["底座"].append(run("底座", f"启动-底座-{r + 1}", "start"))
            raw["Wine（wineserver 在跑）"].append(run("Wine", f"启动-Wine热-{r + 1}", "start"))
        stop()
        try:
            server.wait(timeout=30)
        except subprocess.TimeoutExpired:
            notes.append("wineserver -p 30 秒没退出")
        for r in range(rounds):
            raw["Wine（wineserver 没在跑）"].append(run("Wine", f"启动-Wine冷-{r + 1}", "start"))
            stop()
        for name, results in raw.items():
            start_tally[name] = timing.tally(results)
            starts[name] = [result.took for result in timing.valid(results, name, notes)]
    finally:
        stop()
        try:
            server.wait(timeout=30)
        except subprocess.TimeoutExpired:
            server.kill()
            try:
                server.wait(timeout=30)
            except subprocess.TimeoutExpired:
                notes.append("wineserver -p 杀了 30 秒还没退出")

    lines = [f"# {rounds} 轮，{time.strftime('%Y-%m-%d %H:%M')}，{timing.interpreter()}，中位数（最小～最大）",
             "调用\t底座（纳秒）\tWine（纳秒）\tWine ÷ 底座"]
    names = list(dict.fromkeys(list(calls["底座"]) + list(calls["Wine"])))
    for name in names:
        cells = []
        medians = []
        for side in sides:
            values = calls[side].get(name, [])
            numbers = [float(v) for v in values if v != "-"]
            if numbers:
                m = statistics.median(numbers)
                medians.append(m)
                cells.append(f"{m:.0f}（{min(numbers):.0f}～{max(numbers):.0f}）")
            else:
                medians.append(None)
                cells.append("量不了" if values else "没跑")
        ratio = f"{medians[1] / medians[0]:.2f}" if None not in medians else "-"
        lines.append(f"{name}\t" + "\t".join(cells) + f"\t{ratio}")
    lines.append("整套跑的次数\t" + "\t".join(full_tally.get(side, "没跑") for side in sides) + "\t")
    lines.append("冷启动到退出\t毫秒\t次数\t")
    for name, values in starts.items():
        ms = [v * 1000 for v in values]
        times = f"{statistics.median(ms):.0f}（{min(ms):.0f}～{max(ms):.0f}）" if ms else "没有有效的"
        lines.append(f"{name}\t{times}\t{start_tally.get(name, '没跑')}\t")
    lines += [f"# 不算的：{note}" for note in notes]
    (out / "summary.tsv").write_text("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 0


if __name__ == "__main__":
    sys.exit(main())
