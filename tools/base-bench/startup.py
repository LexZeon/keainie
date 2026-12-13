# SPDX-License-Identifier: MIT
"""B112（ADR 0206）：`keainie run` 和直接 `wine` 冷、热启动交替比。

用法（python3 -I 跑）：
    startup.py <keainie> <环境名> <Wine 的 bin 文件夹> <那个环境的前缀> <exe> <轮数> <结果文件夹>

exe 带参数 `start`（tools/base-bench/bench.c 编出来的进 main 就退出）。热：先起 `wineserver -p`；冷：每次先 `wineserver -k`。
只停这个前缀的 wineserver 和它起的后台服务，用测试环境，别用自己的。
等程序退出、无效的不算都在 timing.py（ADR 0207）。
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
    if len(sys.argv) != 8:
        print(__doc__)
        return 2
    keainie, env_name, wine_bin, prefix, exe, rounds, out = sys.argv[1:]
    rounds = int(rounds)
    out = pathlib.Path(out)
    runs = out / "runs"
    runs.mkdir(parents=True, exist_ok=True)
    notes = []
    env = dict(os.environ, WINEPREFIX=prefix, WINEMSYNC="1", WINEDEBUG="-all,err+all")
    server = [str(pathlib.Path(wine_bin) / "wineserver")]
    sides = {
        "keainie run": ([keainie, "run", env_name, exe, "--", "start"], dict(os.environ)),
        "直接 wine": ([str(pathlib.Path(wine_bin) / "wine"), exe, "start"], env),
    }

    def run(side, label):
        command, side_env = sides[side]
        return timing.timed(command, runs / f"{label}.txt", env=side_env, cwd=str(pathlib.Path(exe).parent), limit=120)

    def stop():
        for problem in (timing.helper(server + ["-k"], env=env, quiet_codes=(0, 1)), timing.helper(server + ["-w"], env=env)):
            if problem:
                notes.append(f"停 wineserver：{problem}")

    raw = {}
    hold = None
    try:
        for side in sides:
            run(side, f"热身-{side}")  # 映射盘符、套设置
        hold = subprocess.Popen(server + ["-p"], env=env, stdin=subprocess.DEVNULL)
        time.sleep(1)
        for r in range(rounds):
            for side in (list(sides) if r % 2 == 0 else list(reversed(sides))):
                raw.setdefault(("热", side), []).append(run(side, f"热-{side}-{r + 1}"))
        stop()
        hold.wait(timeout=30)
        for r in range(rounds):
            for side in (list(sides) if r % 2 == 0 else list(reversed(sides))):
                stop()
                raw.setdefault(("冷", side), []).append(run(side, f"冷-{side}-{r + 1}"))
    finally:
        stop()
        if hold is not None and hold.poll() is None:
            hold.kill()
            hold.wait(timeout=30)
    lines = [f"# {rounds} 轮，{time.strftime('%Y-%m-%d %H:%M')}，{timing.interpreter()}，中位数（最小～最大）"]
    for (kind, side), results in raw.items():
        ms = [result.took * 1000 for result in timing.valid(results, f"{kind}、{side}", notes)]
        times = f"{statistics.median(ms):.0f} 毫秒（{min(ms):.0f}～{max(ms):.0f}）" if ms else "没有有效的"
        lines.append(f"{kind}\t{side}\t{times}\t{timing.tally(results)}")
    lines += [f"# 不算的：{note}" for note in notes]
    (out / "summary.tsv").write_text("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 0


if __name__ == "__main__":
    sys.exit(main())
