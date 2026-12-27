# SPDX-License-Identifier: MIT
"""python3 tools/base-bench/glcompare.py <运行时> <工作夹> [--window]

分账要 Mesa 的头文件：MESA_INCLUDE=<Mesa 源码>/include。默认无窗口。--window 只供维护者在真机手动比较有窗口的换帧。
每次在新目录里跑，保留进程号、原始输出、逐项计时和采样。
"""
import collections
import os
from pathlib import Path
import subprocess
import sys
import tempfile


def summarize(lines):
    groups = collections.defaultdict(collections.Counter)
    symbols = collections.defaultdict(collections.Counter)
    for line in lines.splitlines():
        fields = line.split("\t")
        if len(fields) != 4:
            print(line)
            continue
        task, n, lib, symbol = fields
        # 只认能归属的采样点。公共函数、系统库、没有符号的都另列。
        if "libgallium" in lib:
            if "zink_" in symbol:
                group = "Zink"
            elif symbol.startswith(("st_", "_mesa_", "vbo_", "_vbo_", "mesa_")):
                group = "Mesa 前端和状态跟踪"
            else:
                group = "Gallium 其他"
        elif "libvulkan_kosmickrisp" in lib:
            group = "Metal 桥接" if symbol.startswith("mtl_") else "KosmicKrisp"
        elif lib.startswith("Metal"):
            group = "Metal 系统库"
        else:
            group = "其余或未知"
        groups[task][group] += int(n)
        symbols[task][lib + " " + symbol] += int(n)
    for task, group in groups.items():
        total = sum(group.values())
        print(task, total, "点", "，".join(f"{k} {n/total:.1%}" for k, n in group.most_common()))
        for key, n in symbols[task].most_common(10):
            print(" ", n, key[:135])


def invoke(name, cmd, env):
    cwd = work / name
    cwd.mkdir()
    with (cwd / "log").open("wb") as log, (cwd / "stdout").open("wb") as out:
        child = subprocess.Popen(["nice", *cmd], cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                                 stdout=out, stderr=log)
        (cwd / "pid").write_text(str(child.pid))
        try:
            code = child.wait(timeout=180)
        except subprocess.TimeoutExpired:
            child.kill()
            code = child.wait()
    lines = (cwd / "stdout").read_text(errors="replace")
    logs = (cwd / "log").read_text(errors="replace")
    print(name, "退出码", code, flush=True)
    if name.startswith("profile"):
        summarize(lines)
    else:
        print(lines.rstrip())
    print("\n".join(line for line in logs.splitlines() if "底座的 OpenGL" in line))
    if code:
        print("\n".join(line for line in logs.splitlines() if "底座的 OpenGL" not in line)[-800:])
    return code == 0, lines, logs


def run():
    env = dict(os.environ, KEAINIE_HOME=str(work / "home"), KEAINIE_BASE_RT=str(rt),
               KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_ONE_DISPLAY="1", KEAINIE_BASE_GL_TIME="1")
    for key in ("KEAINIE_BASE_STAGE", "KEAINIE_BASE_HOME", "KEAINIE_BASE_GL_DIRECT", "KEAINIE_BASE_GL"):
        env.pop(key, None)
    if window:
        env.pop("KEAINIE_BASE_HEADLESS")
    (work / "home").mkdir()
    base = [rt / "bin/keainie-base", "--ntdll-start", rt / "lib/wine/x86_64-windows/ntdll.dll"]
    tests = [("glnew", here.parent / "nt-answers/glnew.c")]
    if not window:
        tests += [("glspeed", here / "glspeed.c"), ("d3d9speed", here / "d3d9speed.c")]
    for name, source in tests:
        subprocess.run(["nice", "x86_64-w64-mingw32-gcc", "-O2", "-static", source, "-o", work / (name+".exe"),
                        "-luser32", "-lgdi32", "-lopengl32"], check=True)
    good = True
    for name, _ in tests:
        for driver in ("apple", "mesa"):
            variant = dict(env, KEAINIE_BASE_GL=driver)
            cmd = [*base, work / (name+".exe")]
            if name == "glnew":
                cmd.append("old")
            for direct in ([True, False] if name == "glnew" else [False]):
                opts = dict(variant, KEAINIE_BASE_GL_DIRECT="1") if direct else variant
                label = f"{name}-{driver}" + ("-direct" if direct else "")
                ok, lines, logs = invoke(label, cmd, opts)
                profile = "Core" if name == "d3d9speed" else "Legacy"
                expected = ("CGL" if driver == "apple" else "Mesa") + " " + profile
                ok &= expected in logs
                if name == "glnew":
                    ok &= "1000 swaps ms=" in lines and "done" in lines and "nextDrawable" in logs
                elif name == "glspeed":
                    ok &= lines.count("读回 100 次") == 2
                else:
                    ok &= "done" in lines
                if not ok:
                    print(label, "无有效结果，检查日志和实际驱动", expected)
                    good = False
    if not window:
        exe = work / "glprofile"
        subprocess.run(["nice", "clang", "-arch", "x86_64", "-O2", "-Wall", "-Werror", *(["-I" + os.environ["MESA_INCLUDE"]] if "MESA_INCLUDE" in os.environ else []),
                        here / "glprofile.c", "-o", exe], check=True)
        for i in range(3):
            ok, lines, _ = invoke(f"profile-{i}", [exe, rt / "lib/keainie/mesa/libEGL.1.dylib"], env)
            if not ok or "版本 4.5" not in lines:
                good = False
                break
    return good


if __name__ == "__main__":
    if len(sys.argv) not in (3, 4) or (len(sys.argv)==4 and sys.argv[3]!="--window"):
        sys.exit(__doc__)
    rt, parent = map(lambda s: Path(s).resolve(), sys.argv[1:3])
    here = Path(__file__).resolve().parent
    window = len(sys.argv) == 4
    parent.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="window-" if window else "headless-", dir=parent))
    # peer 的 Unix 套接字路径还有长度上限，临时目录少套一层。
    os.environ.update(TMPDIR=str(parent), CARGO_INCREMENTAL="0", CARGO_PROFILE_DEV_DEBUG="0",
                      CARGO_PROFILE_TEST_DEBUG="0", CARGO_TARGET_DIR=str(Path("target-cx").resolve()),
                      CLANG_MODULE_CACHE_PATH=str(work / "modules"))
    print(work, flush=True)
    sys.exit(0 if run() else 1)
