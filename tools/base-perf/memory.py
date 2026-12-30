#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""空程序和多行编辑框各开一份、十份。只取自己启动的进程，全部自己退出。"""
import argparse
import os
from pathlib import Path
import runpy
import subprocess
import tempfile
import time

# ADR 0298，苹果 <sys/resource.h> 的 ri_phys_footprint，单位是字节。
snapshot = runpy.run_path(str(Path(__file__).with_name("rusage.py")))["snapshot"]


def measure(home, env, exe, count, details, trial=1, warmup=False):
    done = home / "done"
    done.unlink(missing_ok=True)
    children = []
    try:
        for _ in range(count):
            child = subprocess.Popen([base, "--ntdll-start", ntdll, exe], cwd=home, env=env,
                                     stdin=subprocess.DEVNULL, stdout=subprocess.PIPE)
            children.append(child)
            if child.stdout.readline().strip() != b"ready":
                raise SystemExit(f"{exe.name} 没有就绪")
        time.sleep(0.5)
        pids = [p.pid for p in children]
        sizes = []
        peaks = []
        for child in children:
            info = snapshot(child.pid)
            if info is None or child.poll() is not None:
                raise SystemExit(f"{exe.name} 取不到进程 {child.pid} 的实占")
            sizes.append(info["phys_footprint"])
            peaks.append(info["lifetime_max_phys_footprint"])
        print(exe.stem, "预热" if warmup else count, sum(sizes), sizes, flush=True)
        suffix = "cold" if warmup else str(count)
        prefix = output / f"{exe.stem}-{suffix}"
        # ADR 0358：保留逐进程原数，沙盒外能按进程号与 footprint、vmmap 对照。
        for pid, size, peak in zip(pids, sizes, peaks):
            print(prefix.name, trial, pid, size, peak, sep="\t", file=samples, flush=True)
        # 各进程达到峰值的时刻不同，十开的峰值不能加在一起。
        if count == 1:
            print(exe.stem, "首开峰值" if warmup else "单开峰值", peaks[0], flush=True)
        if warmup and exe.stem == "empty":
            seed = home / "base/runtime-registry.seed"
            print("种子", seed.stat().st_size if seed.exists() else "未存下", flush=True)
        if details:
            # 十开时取头尾两份，比较种子和摆好的映像是否来自同一个文件。
            maps = [("vmmap", pids[0])]
            if count > 1:
                maps.append(("last.vmmap", pids[-1]))
            commands = [("footprint", ["footprint", "-f", "bytes", *[a for pid in pids for a in ("-p", str(pid))]])]
            commands.extend((name, ["vmmap", "-w", "-resident", str(pid)]) for name, pid in maps)
            failed = []
            for name, command in commands:
                with prefix.with_suffix("." + name).open("w") as data:
                    result = subprocess.run(command, stdout=data, stderr=subprocess.STDOUT, timeout=10, env=env)
                if result.returncode:
                    failed.append(f"{name} 退出 {result.returncode}")
            if failed:
                raise SystemExit("，".join(failed))
    finally:
        done.touch()
        codes = [p.wait() for p in children]
    if any(codes):
        raise SystemExit(f"退出码 {codes}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("base", type=Path)
    parser.add_argument("rt", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--details", action="store_true", help="另存 footprint、vmmap，须在沙盒外使用")
    parser.add_argument("--singles", type=int, choices=range(1, 6), default=1, help="单开重复几次")
    args = parser.parse_args()
    base, rt, output = args.base.absolute(), args.rt.absolute(), args.output.absolute()
    ntdll = rt / "lib/wine/x86_64-windows/ntdll.dll"
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as folder, (output / "samples.tsv").open("w") as samples:
        print("组", "轮", "进程号", "实占字节", "峰值字节", sep="\t", file=samples)
        home = Path(folder)
        # 不继承别的家、批跑设置或拼包时另存种子的路径。
        env = {k: v for k, v in os.environ.items() if not k.startswith("KEAINIE_BASE_")}
        env.update(KEAINIE_HOME=folder, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1",
                   KEAINIE_BASE_RT=str(rt), KEAINIE_BASE_LANG="en-US", TMPDIR=folder)
        for name, flags in [("empty", []), ("edit", ["-DEDITOR", "-luser32"])]:
            exe = home / (name + ".exe")
            subprocess.run(["x86_64-w64-mingw32-gcc", "-O1", "-static", "-o", exe,
                            Path(__file__).with_suffix(".c"), *flags], check=True, env=env)
            measure(home, env, exe, 1, args.details and name == "empty", warmup=True)
            for trial in range(args.singles):
                measure(home, env, exe, 1, args.details and trial == 0, trial=trial + 1)
            measure(home, env, exe, 10, args.details)
        print("images-1 文件数", sum(p.is_file() for p in (home / "base/images-1").glob("*/*")))
