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
"""
import os
import pathlib
import statistics
import subprocess
import sys
import time

here = pathlib.Path(__file__).resolve().parent


def main():
    if len(sys.argv) != 7:
        print(__doc__)
        return 2
    base, ntdll, wine_bin, prefix, rounds, out = sys.argv[1:]
    rounds = int(rounds)
    out = pathlib.Path(out)
    out.mkdir(parents=True, exist_ok=True)
    exe = out / "bench.exe"
    subprocess.run(
        ["x86_64-w64-mingw32-gcc", "-O2", "-Wall", "-Wextra", "-Wno-cast-function-type", "-o", str(exe),
         str(here / "bench.c"), "-ladvapi32"],
        check=True,
    )
    wine_env = dict(os.environ, WINEPREFIX=prefix, WINEMSYNC="1", WINEDEBUG="-all,err+all")
    wine = [str(pathlib.Path(wine_bin) / "wine"), str(exe)]
    wineserver = [str(pathlib.Path(wine_bin) / "wineserver")]
    sides = {
        "底座": ([base, "--ntdll-start", ntdll, str(exe)], dict(os.environ)),
        "Wine": (wine, wine_env),
    }

    def run(side, *args):
        # 输出写进文件，不用管道：Wine 第一次跑会起后台服务（services.exe 等），它们接着拿着管道，
        # 管道就一直不关，等输出的这边卡到超时（2026-12-13 两次，ADR 0204）
        command, env = sides[side]
        text = out / "last-output.txt"
        with open(text, "wb") as sink:
            start = time.perf_counter()
            subprocess.run(command + list(args), env=env, cwd=out, stdout=sink, stderr=subprocess.DEVNULL, timeout=300)
            took = time.perf_counter() - start
        return took, text.read_bytes().decode("utf-8", "replace").replace("\r", "")

    # wineserver -p 一直跑在前台，不等它返回；整个跑完用 -k 停掉。
    # 中途出错（比如哪一次卡住超时）也要停：-k 只停这个前缀的 wineserver 和它起的后台服务，都是这里起的
    server = subprocess.Popen(wineserver + ["-p"], env=wine_env)
    try:
        time.sleep(1)
        # 先各跑一次热身（Rosetta 翻译缓存、文件缓存），不算
        for side in sides:
            run(side, "start")

        calls = {side: {} for side in sides}
        for r in range(rounds):
            order = list(sides) if r % 2 == 0 else list(reversed(sides))
            for side in order:
                _, text = run(side)
                (out / f"{side}-{r + 1}.tsv").write_text(text)
                for line in text.splitlines():
                    parts = line.split("\t")
                    if len(parts) == 3 and parts[0] != "END":
                        calls[side].setdefault(parts[0], []).append(parts[1])

        starts = {"底座": [], "Wine（wineserver 在跑）": [], "Wine（wineserver 没在跑）": []}
        for r in range(rounds):
            starts["底座"].append(run("底座", "start")[0])
            starts["Wine（wineserver 在跑）"].append(run("Wine", "start")[0])
        subprocess.run(wineserver + ["-k"], env=wine_env)
        server.wait(timeout=30)
        for r in range(rounds):
            starts["Wine（wineserver 没在跑）"].append(run("Wine", "start")[0])
            subprocess.run(wineserver + ["-k"], env=wine_env)
            subprocess.run(wineserver + ["-w"], env=wine_env)

    finally:
        subprocess.run(wineserver + ["-k"], env=wine_env, capture_output=True)
        try:
            server.wait(timeout=30)
        except subprocess.TimeoutExpired:
            server.kill()

    lines = [f"# {rounds} 轮，{time.strftime('%Y-%m-%d %H:%M')}，中位数（最小～最大）", "调用\t底座（纳秒）\tWine（纳秒）\tWine ÷ 底座"]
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
    lines.append("冷启动到退出\t毫秒\t\t")
    for name, values in starts.items():
        ms = [v * 1000 for v in values]
        lines.append(f"{name}\t{statistics.median(ms):.0f}（{min(ms):.0f}～{max(ms):.0f}）\t\t")
    (out / "summary.tsv").write_text("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 0


if __name__ == "__main__":
    sys.exit(main())
