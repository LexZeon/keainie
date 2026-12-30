# SPDX-License-Identifier: MIT
"""两个底座比前后（ADR 0205）：同一个 bench.exe 交替经「改以前」和「改以后」的 keainie-base 各跑几轮，取中位数。

用法（python3 -I 跑）：
    compare.py <改以前的 keainie-base> <改以后的 keainie-base> <ntdll.dll> <轮数> <结果文件夹>

环境变量 KEAINIE_BENCH_DPI=1 只量窗口调用，另设 KEAINIE_BENCH_MIXED=1 时切换建窗线程。
和 run.py 一样：每轮先后对调，输出写文件不接管道，冷启动也量（两边都写文件）；
等程序退出、无效的不算都在 timing.py（ADR 0207）。
"""
import os
import pathlib
import statistics
import sys
import time

here = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(here))
import timing  # noqa: E402


def main():
    if len(sys.argv) != 6:
        print(__doc__)
        return 2
    before, after, ntdll, rounds, out = sys.argv[1:]
    rounds = int(rounds)
    out = pathlib.Path(out)
    out.mkdir(parents=True, exist_ok=True)
    exe = out / "bench.exe"
    timing.compile_bench(here / "bench.c", exe)
    runs = out / "runs"
    runs.mkdir(exist_ok=True)
    notes = []
    sides = {"改以前": before, "改以后": after}
    # 两边各一个家：不写进默认的 ~/.keainie/base，也不会轮流把对方的登记项种子作废、每回重备
    homes = {side: str((out / f"home-{at}").resolve()) for at, side in enumerate(sides)}

    def run(side, label, *args):
        bench_args = args
        if not args and os.environ.get("KEAINIE_BENCH_DPI") == "1":
            bench_args = ("mixed" if os.environ.get("KEAINIE_BENCH_MIXED") == "1" else "dpi",)
        return timing.timed([sides[side], "--ntdll-start", ntdll, str(exe), *bench_args], runs / f"{label}.txt", cwd=out,
                            env=dict(os.environ, KEAINIE_HOME=homes[side]), want_end=not args)

    for side in sides:
        run(side, f"热身-{side}", "start")
    full = {side: [] for side in sides}
    raw = {side: [] for side in sides}
    for r in range(rounds):
        order = list(sides) if r % 2 == 0 else list(reversed(sides))
        for side in order:
            full[side].append(run(side, f"{side}-{r + 1}"))
        for side in order:
            raw[side].append(run(side, f"启动-{side}-{r + 1}", "start"))
    calls = {side: {} for side in sides}
    starts = {side: [] for side in sides}
    full_tally = {side: timing.tally(full[side]) for side in sides}
    start_tally = {side: timing.tally(raw[side]) for side in sides}
    for side in sides:
        for result in timing.valid(full[side], f"{side}整套", notes):
            for line in result.text.splitlines():
                parts = line.split("\t")
                if len(parts) == 3 and parts[0] != "END" and parts[1] != "-":
                    calls[side].setdefault(parts[0], []).append(float(parts[1]))
        starts[side] = [result.took * 1000 for result in timing.valid(raw[side], f"{side}启动", notes)]

    lines = [f"# {rounds} 轮，{time.strftime('%Y-%m-%d %H:%M')}，{timing.interpreter()}，中位数（最小～最大）",
             "调用\t改以前（纳秒）\t改以后（纳秒）\t以后 ÷ 以前"]

    def cell(values):
        return f"{statistics.median(values):.0f}（{min(values):.0f}～{max(values):.0f}）" if values else "没有"

    names = list(dict.fromkeys(list(calls["改以前"]) + list(calls["改以后"])))
    for name in names:
        a, b = calls["改以前"].get(name, []), calls["改以后"].get(name, [])
        ratio = f"{statistics.median(b) / statistics.median(a):.2f}" if a and b else "-"
        lines.append(f"{name}\t{cell(a)}\t{cell(b)}\t{ratio}")
    a, b = starts["改以前"], starts["改以后"]
    ratio = f"{statistics.median(b) / statistics.median(a):.2f}" if a and b else "-"
    lines.append(f"冷启动到退出（毫秒）\t{cell(a)}\t{cell(b)}\t{ratio}")
    lines.append(f"整套跑的次数\t{full_tally['改以前']}\t{full_tally['改以后']}\t-")
    lines.append(f"冷启动的次数\t{start_tally['改以前']}\t{start_tally['改以后']}\t-")
    lines += [f"# 不算的：{note}" for note in notes]
    (out / "summary.tsv").write_text("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 0


if __name__ == "__main__":
    sys.exit(main())
