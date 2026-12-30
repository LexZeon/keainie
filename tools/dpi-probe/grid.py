# SPDX-License-Identifier: MIT
# ADR 0331。只用台子，不碰 Mac 的鼠标。参数是底座、ntdll.dll、编好的 grid.exe，运行时和底座的家由调用者给。
import os
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import time

base, ntdll, grid = [str(Path(a).resolve()) for a in sys.argv[1:]]
for scale, mode in [(1, "aware"), (2, "unaware"), (2, "aware"), (2, "mixed")]:
    s = scale if mode != "unaware" else 1
    stage = Path(tempfile.mkdtemp(prefix="grid-", dir=Path(os.environ["KEAINIE_HOME"]).resolve()))
    env = dict(os.environ, KEAINIE_BASE_STAGE=str(stage), KEAINIE_BASE_HEADLESS="1", KEAINIE_BASE_SCALE=str(scale))
    log, commands, image = stage / "log", stage / "in", stage / "grid.bmp"
    commands.touch()
    print(scale, mode, stage, flush=True)
    with log.open("w") as out, subprocess.Popen([base, "--ntdll-start", ntdll, grid, mode], env=env,
                                               cwd=stage, stdout=out, stderr=out) as run:
        def wait_for(test):
            until = time.monotonic() + 20
            while not test():
                if run.poll() is not None or time.monotonic() > until:
                    raise RuntimeError(log.read_text(errors="replace")[-1200:])
                time.sleep(.05)

        def send(line):
            with commands.open("a") as stream:
                print(line, file=stream)

        wait_for(lambda: "paint dpi=" in log.read_text(errors="replace")[-1200:])
        send("move 171 159")
        send(f"shot {image}")
        send("windows")
        wait_for(lambda: image.exists() and (stage / "out").exists() and "window " in (stage / "out").read_text())
        hwnd = next(line.split()[1] for line in (stage / "out").read_text().splitlines() if line.startswith("window ") and "Grid" in line)
        wait_for(lambda: "move screen=171,159" in log.read_text(errors="replace")[-1200:])
        send(f"ime {hwnd}")
        send(f"close {hwnd}")
        if run.wait() != 0:
            raise RuntimeError(log.read_text(errors="replace")[-1200:])
    assert "ime 171 153 172 154" in (stage / "out").read_text().splitlines()
    lines = log.read_text(errors="replace").splitlines()
    print(*[line for line in lines if line.startswith(("caption=", "paint ", "move "))], sep="\n")
    assert f"caption={22*s} menu={19*s} font={-12*s}" in lines
    assert f"paint dpi={s*96} size={180*s}x{90*s} font={-12*s}" in lines
    assert "move screen=171,159 client=71,39 hit=1" in lines
    b = image.read_bytes()
    width, height = struct.unpack_from("<ii", b, 18)
    assert f"screen={width}x{height}" in lines
    start, row = struct.unpack_from("<I", b, 10)[0], (width*3+3) & ~3

    def pixel(x, y):
        i = start + (height-1-120-y)*row + (100+x)*3
        return b[i:i+3]

    good = sum(pixel(x+7, y+9) == bytes([255*((x+y) % 2)])*3 for y in range(31) for x in range(65))
    # BMP 的 BGR 三个字节和按十六进制写的 COLORREF 顺序一样。
    expected = bytes.fromhex(next(line[4:] for line in lines if line.startswith("ink ")))
    actual = b"".join(pixel(x, y) for y in range(44, 44+24*s) for x in range(7, 180*s))
    assert actual == expected
    ink = sum(actual[i:i+3] != b"\xff"*3 for i in range(0, len(actual), 3))
    print(f"{width}x{height} 格子 {good}/2015，字迹 {ink} 像素")
    assert good == 2015 and ink > 0
