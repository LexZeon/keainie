# SPDX-License-Identifier: MIT
"""仓库根运行。先在 base 为 x86_64 编带 ui-audit 的 base-host，见研究记录。"""
import argparse
from collections import Counter
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

root = Path.cwd()
target = root / "target-cx"
build = target / "x86_64-apple-darwin/debug"
rt = root / "rt"
ntdll = rt / "lib/wine/x86_64-windows/ntdll.dll"


def prepare(folder, arch):
    exe = folder / f"{arch}.exe"
    subprocess.run([f"{arch}-w64-mingw32-gcc", "-std=c11", "-Wall", "-Wextra", "-Werror",
                    "-O1", "-static", "tools/nt-answers/stressui.c", "-luser32", "-lgdi32",
                    "-limm32", "-o", exe], check=True, env=dict(os.environ, TMPDIR=str(folder)))
    return exe


def run(folder, exe, seed, lanes, steps, keep, home):
    env = dict(os.environ, TMPDIR=home, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1",
               KEAINIE_BASE_TEST_DISPLAYS="1,2", KEAINIE_BASE_RT=str(rt), KEAINIE_HOME=home,
               KEAINIE_BASE_HOME=f"{home}/base", KEAINIE_BASE_LANG="en-US")
    cmd = [folder / "keainie-base", "--ntdll-start", ntdll, exe, str(seed), str(lanes), str(steps)]
    if keep:
        cmd.append(keep)
    # subprocess 只对本次 Popen 的进程计时，到点终止并等退出。
    with (folder / "log").open("wb") as out:
        try:
            status = subprocess.run(cmd, cwd=home, env=env, stdin=subprocess.DEVNULL,
                                    stdout=out, stderr=out, timeout=50).returncode
        except subprocess.TimeoutExpired:
            status = "timeout"
    return status, (folder / "log").read_text(errors="replace").splitlines()


def audit(lines, seed, n, steps):
    """GetProcessHandleCount 每轮查一次。缺记录、收尾不全也要判失败。"""
    rows = [line.split()[1:] for line in lines if line.startswith("ui-audit ")]
    checks = [line.split()[1:] for line in lines if line.startswith("check ")]
    if len(rows) != steps + 3 or len(checks) != steps + 2:
        return "审计行数不对，请核对 ui-audit 构建"
    if not lines[-1].startswith(f"ok {seed} {n} {steps} "):
        return "缺收尾"
    for i, row in enumerate(rows):
        if len(row) != 8 or not all(s.isdecimal() for s in row):
            return f"审计记录损坏 {row}"
        handles, gdi, dc, canvas, stale, shared, owned, windows = map(int, row)
        if i == 0:
            baseline = handles, gdi, dc, shared, owned
        end = i == len(checks)
        # 每个线程、两个事件在预热前建，最后各关一次。画布按需分配，
        # 不同倍数的孩子可以单独占一张。每张都必须有活窗，收尾必须归零。
        if (handles + (3*n if end else 0), gdi, dc, shared, owned) != baseline or gdi < shared:
            return f"第 {i} 次资源不平 {baseline} -> {row}"
        if end:
            if windows or str(handles) != lines[-1].split()[-1]:
                return f"线程退出后仍有窗口或句柄读数不符 {row}"
            live = 0
        else:
            check = checks[i]
            if len(check) != n+2 or check[0] != str(handles) or not check[1].isdecimal():
                return f"第 {i} 次句柄或动作数不符"
            live = int(check[1])
            if windows != live:
                return f"第 {i} 次窗口数不平 {live} -> {windows}"
        valid = canvas == 0 if not live else 0 < canvas <= live
        if stale or not valid:
            return f"第 {i} 次画布不平 {row}"
    return None


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--arch", choices=["x86_64", "i686"])
    parser.add_argument("--seed", type=int, default=1)
    parser.add_argument("--count", type=int, default=1)
    parser.add_argument("--lanes", type=int, choices=range(1, 5))
    parser.add_argument("--steps", type=int, default=48)
    parser.add_argument("--keep", help="仅保留这些轮次的动作，编号从 1 起，用逗号分隔")
    parser.add_argument("--verbose", action="store_true")
    args = parser.parse_args()
    if not (1 <= args.steps <= 512 and args.count > 0 and 0 < args.seed <= 2**32-args.count):
        parser.error("步数 1～512，种子须在 1～4294967295")
    if args.keep is not None:
        if not all(s.isascii() and s.isdecimal() and 1 <= int(s) <= args.steps for s in args.keep.split(",")):
            parser.error("保留的轮次必须在 1 到总步数之间")
    failures = 0
    with tempfile.TemporaryDirectory(dir=target, prefix="stressui-") as tmp:
        folder = Path(tmp)
        shutil.copy(build / "keainie-base", folder)
        (folder / "libbase_host.dylib").symlink_to(build / "libbase_host.dylib")
        newest = max(build.glob("build/base-host/*/out/winemac.so"), key=lambda p: p.stat().st_mtime)
        for lib in newest.parent.glob("*.so"):
            (folder / lib.name).symlink_to(lib)
        home = tempfile.mkdtemp(dir=folder)
        for arch in ([args.arch] if args.arch else ["x86_64", "i686"]):
            exe = prepare(folder, arch)
            counts = Counter()
            passed = 0
            for seed in range(args.seed, args.seed + args.count):
                n = args.lanes or 1 + (seed-1) % 4
                status, lines = run(folder, exe, seed, n, args.steps, args.keep, home)
                status = status or audit(lines, seed, n, args.steps)
                if status or args.verbose:
                    print(*lines, sep="\n")
                if status:
                    failures += 1
                    print("BAD", arch, seed, n, status, flush=True)
                else:
                    passed += 1
                    for line in lines:
                        if line.startswith("check "):
                            counts.update(line.split()[3:])
                    print(arch, lines[-1], flush=True)
            print(arch, f"passed={passed}/{args.count}", dict(sorted(counts.items())), flush=True)
    return int(failures > 0)


if __name__ == "__main__":
    raise SystemExit(main())
