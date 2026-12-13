# SPDX-License-Identifier: MIT
"""两个底座比前后（ADR 0205）：同一个 bench.exe 交替经「改以前」和「改以后」的 keainie-base 各跑几轮，取中位数。

用法（python3 -I 跑）：
    compare.py <改以前的 keainie-base> <改以后的 keainie-base> <ntdll.dll> <轮数> <结果文件夹>

和 run.py 一样：每轮先后对调，输出写文件不接管道，冷启动也量（两边都写文件）。
"""
import pathlib
import statistics
import subprocess
import sys
import time

here = pathlib.Path(__file__).resolve().parent


def main():
    if len(sys.argv) != 6:
        print(__doc__)
        return 2
    before, after, ntdll, rounds, out = sys.argv[1:]
    rounds = int(rounds)
    out = pathlib.Path(out)
    out.mkdir(parents=True, exist_ok=True)
    exe = out / "bench.exe"
    subprocess.run(
        ["x86_64-w64-mingw32-gcc", "-O2", "-Wall", "-Wextra", "-Wno-cast-function-type", "-o", str(exe),
         str(here / "bench.c"), "-ladvapi32"],
        check=True,
    )
    sides = {"改以前": before, "改以后": after}

    def run(side, *args):
        text = out / "last-output.txt"
        with open(text, "wb") as sink:
            start = time.perf_counter()
            subprocess.run([sides[side], "--ntdll-start", ntdll, str(exe), *args], stdout=sink,
                           stderr=subprocess.DEVNULL, cwd=out, timeout=300)
            took = time.perf_counter() - start
        return took, text.read_bytes().decode("utf-8", "replace").replace("\r", "")

    for side in sides:
        run(side, "start")  # 热身
    calls = {side: {} for side in sides}
    starts = {side: [] for side in sides}
    for r in range(rounds):
        order = list(sides) if r % 2 == 0 else list(reversed(sides))
        for side in order:
            _, text = run(side)
            (out / f"{side}-{r + 1}.tsv").write_text(text)
            for line in text.splitlines():
                parts = line.split("\t")
                if len(parts) == 3 and parts[0] != "END" and parts[1] != "-":
                    calls[side].setdefault(parts[0], []).append(float(parts[1]))
        for side in order:
            starts[side].append(run(side, "start")[0] * 1000)

    lines = [f"# {rounds} 轮，{time.strftime('%Y-%m-%d %H:%M')}，中位数（最小～最大）", "调用\t改以前（纳秒）\t改以后（纳秒）\t以后 ÷ 以前"]

    def cell(values):
        return f"{statistics.median(values):.0f}（{min(values):.0f}～{max(values):.0f}）" if values else "没有"

    names = list(dict.fromkeys(list(calls["改以前"]) + list(calls["改以后"])))
    for name in names:
        a, b = calls["改以前"].get(name, []), calls["改以后"].get(name, [])
        ratio = f"{statistics.median(b) / statistics.median(a):.2f}" if a and b else "-"
        lines.append(f"{name}\t{cell(a)}\t{cell(b)}\t{ratio}")
    a, b = starts["改以前"], starts["改以后"]
    lines.append(f"冷启动到退出（毫秒）\t{cell(a)}\t{cell(b)}\t{statistics.median(b) / statistics.median(a):.2f}")
    (out / "summary.tsv").write_text("\n".join(lines) + "\n")
    print("\n".join(lines))
    return 0


if __name__ == "__main__":
    sys.exit(main())
