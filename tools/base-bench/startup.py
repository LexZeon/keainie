# SPDX-License-Identifier: MIT
"""B112（ADR 0206）：`keainie run` 和直接 `wine` 冷、热启动交替比。

用法（python3 -I 跑）：
    startup.py <keainie> <环境名> <Wine 的 bin 文件夹> <那个环境的前缀> <exe> <轮数> <结果文件夹>

exe 带参数 `start`（tools/base-bench/bench.c 编出来的进 main 就退出）。热：先起 `wineserver -p`；冷：每次先 `wineserver -k`。
只停这个前缀的 wineserver 和它起的后台服务，用测试环境，别用自己的。
"""
import os, statistics, subprocess, sys, time, pathlib
if len(sys.argv) != 8:
    sys.exit(__doc__)
keainie, env_name, wine_bin, prefix, exe, rounds, out = sys.argv[1:]
rounds = int(rounds); out = pathlib.Path(out)
env = dict(os.environ, WINEPREFIX=prefix, WINEMSYNC="1", WINEDEBUG="-all,err+all")
server = [wine_bin + "/wineserver"]
sides = {
    "keainie run": ([keainie, "run", env_name, exe, "--", "start"], dict(os.environ)),
    "直接 wine": ([wine_bin + "/wine", exe, "start"], env),
}
def run(side):
    cmd, e = sides[side]
    with open(out / "last.txt", "wb") as f:
        t = time.perf_counter()
        r = subprocess.run(cmd, env=e, stdout=f, stderr=subprocess.STDOUT, cwd=str(pathlib.Path(exe).parent), timeout=120)
        took = (time.perf_counter() - t) * 1000
    if r.returncode != 0:
        print(side, "退出码", r.returncode, (out / "last.txt").read_text(errors="replace")[:300])
    return took
def stop():
    subprocess.run(server + ["-k"], env=env, capture_output=True)
    subprocess.run(server + ["-w"], env=env, capture_output=True)
res = {}
try:
    for side in sides: run(side)  # 热身：映射盘符、套设置
    hold = subprocess.Popen(server + ["-p"], env=env); time.sleep(1)
    for r in range(rounds):
        for side in (list(sides) if r % 2 == 0 else list(reversed(sides))):
            res.setdefault(("热", side), []).append(run(side))
    stop(); hold.wait(timeout=30)
    for r in range(rounds):
        for side in (list(sides) if r % 2 == 0 else list(reversed(sides))):
            stop()
            res.setdefault(("冷", side), []).append(run(side))
finally:
    stop()
for (k, side), v in res.items():
    print(f"{k}\t{side}\t{statistics.median(v):.0f} 毫秒（{min(v):.0f}～{max(v):.0f}）")
