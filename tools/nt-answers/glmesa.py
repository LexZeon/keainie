# SPDX-License-Identifier: MIT
"""python3 tools/nt-answers/glmesa.py <运行时> <工作夹>
在同一台 Mac 上跑，全部无窗口。每次启动都留着标准输出、日志、进程号和台子给的图。
"""
import os
from pathlib import Path
import re
import struct
import subprocess
import sys
import tempfile
import time


def picture(path, resized, gray=0):
    # 台子给的 24 位 BMP 是从下往上。三角形下宽上窄，另取两个不对称的点查方向。
    if not path.is_file():
        return False
    data = path.read_bytes()
    if len(data) < 54 or data[:2] != b"BM":
        return False
    w, h = struct.unpack_from("<ii", data, 18)

    def rgb(x, y):
        i = 54 + (h - 1 - y) * ((3 * w + 3) & ~3) + x * 3
        return data[i:i + 3][::-1].hex()

    if gray:
        p = bytes.fromhex(rgb(128, 128))
        return len(p) == 3 and all(abs(c - gray) <= 2 for c in p)
    if resized:
        return rgb(259, 213) == rgb(65, 65) == "00ff00"
    return (rgb(128, 128), rgb(65, 65), rgb(150, 96), rgb(150, 160)) == (
        "ff0000", "0000ff", "0000ff", "ff0000")


def run(exe, mode, backend="auto"):
    stage = exe.parent / (mode + "-" + backend)
    stage.mkdir()
    env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_STAGE=str(stage),
               KEAINIE_HOME=str(exe.parent / "home"), KEAINIE_BASE_ONE_DISPLAY="1", KEAINIE_BASE_RT=str(rt))
    env.pop("KEAINIE_BASE_HOME", None)
    env.pop("KEAINIE_BASE_GL", None)
    env.pop("KEAINIE_BASE_GL_DIRECT", None)
    if mode in ("probe", "errors"):
        env["KEAINIE_BASE_GL_TIME"] = "1"
    if backend != "auto":
        env["KEAINIE_BASE_GL"] = backend
    cmd = ["nice", rt / "bin/keainie-base", "--ntdll-start", rt / "lib/wine/x86_64-windows/ntdll.dll", exe, mode]
    out = stage / "stdout"
    shot = stage / "screen.bmp"
    with out.open("wb") as output, (stage / "log").open("wb") as log:
        child = subprocess.Popen(cmd, cwd=stage, env=env, stdin=subprocess.DEVNULL, stdout=output, stderr=log)
        (stage / "pid").write_text(str(child.pid))
        deadline = time.monotonic() + (360 if mode == "formats" else 120)
        asked = False
        while child.poll() is None:
            if not asked and b"present ok" in out.read_bytes():
                (stage / "in").write_text(f"wait 500\nwindows\nshot {shot}\n")
                asked = True
            if time.monotonic() > deadline:
                child.kill()
                child.wait()
                break
            time.sleep(.05)
    lines = out.read_text(errors="replace")
    return child.returncode == 0 and "done" in lines, lines, shot


def check(cpu, exe):
    passed = True

    def report(name, ok, extra=""):
        nonlocal passed
        passed &= bool(ok)
        print(f"{cpu} {name} {'过' if ok else '没过'} {extra}".rstrip(), flush=True)

    ok, lines, shot = run(exe, "probe")
    report("仅查 WGL", ok and "载库" not in (shot.parent / "log").read_text(errors="replace"), lines.splitlines()[0] if lines else "")
    ok, lines, shot = run(exe, "errors")
    report("探测时绑定错误码", ok and "载库" not in (shot.parent / "log").read_text(errors="replace"), lines.strip())
    for mode in ("cold-lists", "cold-attr"):
        ok, lines, shot = run(exe, mode)
        report(mode + " 首次绘图前共享", ok)
    ok, lines, shot = run(exe, "hold")
    report("普通创建给最高兼容版", ok and "initial=4.5 (Compatibility Profile)" in lines)
    for name in ("130", "330", "glBegin"):
        report(name, any(line.startswith(name + " center=") and line.endswith(" ok") for line in lines.splitlines()))
    report("3.3 兼容上屏和方向", ok and picture(shot, False))
    for mode, name in (("450", "450 兼容"), ("core", "450 核心"), ("switch", "单线程来回切"),
                       ("threads", "双线程各画各的"), ("share", "共享列表和跨驱动拒绝"), ("map", "映射首尾"),
                       ("resize", "改变大小和行距"), ("window", "先删窗口"), ("context", "先删上下文再用 GDI")):
        ok, lines, shot = run(exe, mode)
        if mode == "threads":
            report(name, "parallel=1 worker=0" in lines)
            report("未解绑退出再接手", ok and "detach=1" in lines)
        elif mode == "resize":
            report(name, ok and picture(shot, True))
        else:
            report(name, ok)
    for backend, expected in (("apple", "2.1"), ("mesa", "4.5")):
        ok, lines, shot = run(exe, "formats", backend)
        ok = ok and f"initial={expected}" in lines
        total = re.search(r"formats=(\d+) paired=16 parallel=1 legacy=\d+", lines)
        tested = re.findall(r"^format=(\d+) .* ok$", lines, re.M)
        report(backend + " 像素格式、解析、灰阶、DC、改大小和双线程共享",
               ok and total and list(map(int, tested)) == list(range(1, int(total[1]) + 1))
               and "shared=1 worker=0" in lines and "FAIL" not in lines,
               total[0] if ok and total else str(shot.parent / "stdout"))
        report(backend + " sRGB 半灰上屏", ok and (picture(shot, False, gray=188)
                                                    # 苹果的驱动：多重采样时清屏不编码（glnew.c）
                                                    or backend == "apple" and picture(shot, False, gray=128)))
        ok, lines, shot = run(exe, "old", backend)
        ms = re.search(r"1000 swaps ms=([.0-9]+)", lines)
        report(backend + " 连换一千次", ok and ms and f"initial={expected}" in lines and picture(shot, False),
               ms[1] + " 毫秒" if ms else "")
    return passed


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    rt, work = (Path(p).resolve() for p in sys.argv[1:])
    work.mkdir(parents=True, exist_ok=True)
    os.environ.update(TMPDIR=str(work), CARGO_INCREMENTAL="0", CARGO_PROFILE_DEV_DEBUG="0",
                      CARGO_PROFILE_TEST_DEBUG="0", CARGO_TARGET_DIR=str(Path("target-cx").resolve()))
    success = True
    for arch in ("x86_64", "i686"):
        folder = Path(tempfile.mkdtemp(prefix=arch + "-", dir=work))
        print(folder, flush=True)
        (folder / "home").mkdir()
        exe = folder / "glnew.exe"
        cmd = ["nice", arch + "-w64-mingw32-gcc", "-O1", "-static", "-Wall", "-Wextra", "-Werror",
               Path(__file__).with_name("glnew.c"), "-lopengl32", "-lgdi32", "-luser32", "-o", exe]
        subprocess.run(cmd, check=True)
        success &= check(arch, exe)
    sys.exit(0 if success else 1)
