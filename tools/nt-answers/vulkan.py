# SPDX-License-Identifier: MIT
"""B149。python3 tools/nt-answers/vulkan.py <材料文件夹> <工作文件夹>
运行时已经有底座和驱动。编两种位数，检查读回和台子上的图，另量同一道老题。
"""
import os
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile


def picture(path, program):
    # cocoa::bmp 的 24 位 BMP，自下而上。两个探针都在 (64,64) 开 128×128 的无边框窗口。
    if not path.exists():
        print("没有台子的图")
        return False
    data = path.read_bytes()
    width, height = struct.unpack_from("<ii", data, 18)

    def rgb(x, y):
        i = 54 + (height - 1 - y) * ((width * 3 + 3) & ~3) + x * 3
        return data[i:i + 3][::-1].hex()

    pair = rgb(128, 128), rgb(65, 65)
    print("台子中间、角上", *pair)
    return pair == (("00ff00", "000000") if program == "vktri" else ("ff0000", "0000ff"))


def run(exe, arg, zink):
    stage = Path(tempfile.mkdtemp(prefix=exe.stem + "-", dir=work))
    print(exe, arg, stage, flush=True)
    env = dict(os.environ, KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_STAGE=str(stage),
               KEAINIE_HOME=str(work / "home"), KEAINIE_BASE_ONE_DISPLAY="1",
               KEAINIE_BASE_RT=str(rt), KEAINIE_BASE_ZINK="1" if zink else "0")
    env.pop("KEAINIE_BASE_HOME", None)
    cmd = ["nice", rt / "bin/keainie-base", "--ntdll-start", rt / "lib/wine/x86_64-windows/ntdll.dll", exe, arg]
    with (stage / "log").open("wb") as log:
        with subprocess.Popen(cmd, cwd=stage, env=env, stdin=subprocess.DEVNULL,
                              stdout=subprocess.PIPE, stderr=log) as child:
            (stage / "pid").write_text(str(child.pid))
            for line in child.stdout:
                print(line.decode(errors="replace").rstrip(), flush=True)
                if line.strip() == b"present ok" and arg == "hold":
                    # 等探针自己报上屏再截，头一回编着色器可能慢。
                    (stage / "in").write_text(f"wait 500\nwindows\nshot {stage / 'screen.bmp'}\n")
    print((stage / "log").read_text(errors="replace"), end="")
    print("退出码", child.returncode)
    return child.returncode == 0 and (arg != "hold" or picture(stage / "screen.bmp", exe.stem))


def build(cpu):
    # 题目和 DLL 用各自的空文件夹；不改被测程序和运行时的系统目录。
    folder = Path(tempfile.mkdtemp(prefix=cpu + "-", dir=work))
    system = folder / "system"
    system.mkdir()
    cc = ["nice", cpu + "-w64-mingw32-gcc", "-O1", "-static", "-Wall", "-Wextra", "-Werror"]
    subprocess.run(cc + ["-I", materials / "wine/include", here / "vktri.c", "-o",
                         folder / "vktri.exe", "-luser32"], check=True)
    subprocess.run(cc + [here / "glnew.c", "-o", folder / "glnew.exe",
                         "-lopengl32", "-lgdi32", "-luser32"], check=True)
    shutil.copyfile(folder / "glnew.exe", system / "glnew.exe")
    for name in ("opengl32.dll", "libgallium_wgl.dll", "libz-1.dll"):
        shutil.copyfile(materials / ("gl-" + cpu) / "bin" / name, folder / name)
    return folder


if __name__ == "__main__":
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    here = Path(__file__).resolve().parent
    materials, work = (Path(p).resolve() for p in sys.argv[1:])
    rt = materials / "rt"
    (work / "home").mkdir(parents=True, exist_ok=True)
    os.environ.update(TMPDIR=str(work), CARGO_INCREMENTAL="0", CARGO_PROFILE_DEV_DEBUG="0",
                      CARGO_PROFILE_TEST_DEBUG="0", CARGO_TARGET_DIR=str(Path("target-cx").resolve()))
    ok = True
    for arch in ("x86_64", "i686"):
        folder = build(arch)
        ok &= run(folder / "vktri.exe", "init", False)
        ok &= run(folder / "vktri.exe", "hold", False)
        ok &= run(folder / "glnew.exe", "hold", True)
        ok &= run(folder / "system/glnew.exe", "old", False)
        ok &= run(folder / "glnew.exe", "old", True)
    sys.exit(0 if ok else 1)
