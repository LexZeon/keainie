#!/usr/bin/env python3
# SPDX-License-Identifier: LGPL-2.1-or-later
"""子窗口上的 D3D 画面在真的 Mac 窗口里露出来的，和真 Windows 从屏幕上读到的逐点对（childview.c）。

不开窗口那条路的画面是底座自己拼的，真窗口的是 macOS 照视图拼的，两条路各走各的：一条全对，另一条可以一点都没有。

用法：KEAINIE_HOME=<家> childview.py <keainie-base> <ntdll.dll> <childview.exe> <window-of> [截图留在哪]
window-of 从 tools/milestones/window-of.c 编。
会在屏幕上开窗口，外面套 tools/milestones/idle.sh。"""
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

WIDE, HIGH, STEP = 400, 280, 40
LETTERS = {(1, 0, 0): "r", (0, 1, 0): "g", (1, 1, 0): "y", (0, 0, 1): "b", (1, 1, 1): "w"}


def pixels(path):
    """截图换成没压的 BMP 再读：宽、高、取一点的颜色。"""
    bmp = path.with_suffix(".bmp")
    subprocess.run(["/usr/bin/sips", "-s", "format", "bmp", str(path), "--out", str(bmp)], check=True,
                   stdout=subprocess.DEVNULL)
    data = bmp.read_bytes()
    bmp.unlink()
    start = int.from_bytes(data[10:14], "little")
    wide = int.from_bytes(data[18:22], "little", signed=True)
    high = int.from_bytes(data[22:26], "little", signed=True)
    each = int.from_bytes(data[28:30], "little") // 8
    row = (wide * each + 3) // 4 * 4

    def at(x, y):
        line = y if high < 0 else high - 1 - y
        b, g, r = data[start + line * row + x * each:][:3]
        return LETTERS.get((int(r > 128), int(g > 128), int(b > 128)), ".")

    return wide, abs(high), at


def main():
    if len(sys.argv) not in (5, 6) or "KEAINIE_HOME" not in os.environ:
        sys.exit(__doc__)
    base, ntdll, program, finder = sys.argv[1:5]
    shots = Path(sys.argv[5] if len(sys.argv) == 6 else tempfile.mkdtemp(prefix="childview-"))
    shots.mkdir(parents=True, exist_ok=True)
    truth = Path(__file__).parent / "childview" / "windows-2025.tsv"
    want = {}
    for line in truth.read_text(encoding="utf-8").splitlines():
        name, row, letters = line.split("\t")
        want.setdefault(name, []).append(letters) if int(row) else want.__setitem__(name, [letters])
    environment = {**os.environ, "KEAINIE_BASE_SHOW_ON": "1"}
    run = subprocess.Popen([base, "--ntdll-start", ntdll, program, "wait"], stdin=subprocess.PIPE,
                           stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, env=environment)
    good = bad = 0
    try:
        for raw in run.stdout:
            line = raw.decode("utf-8", "replace").strip()
            if not line.startswith("=="):
                continue
            name = line[2:]
            windows = subprocess.run([finder, str(run.pid), "all"], capture_output=True, text=True).stdout.split("\n")
            windows = [re.split(r"\s+", w.strip()) for w in windows if w.strip()]
            # 两扇一样大，「另一扇」在右边
            windows = sorted((w for w in windows if (w[1], w[2]) == (str(WIDE), str(HIGH))), key=lambda w: int(w[3]))
            for which, window in zip((name, name + " 另一扇"), windows):
                shot = shots / f"{which.replace(' ', '_')}.png"
                subprocess.run(["/usr/sbin/screencapture", "-x", "-o", "-l", window[0], str(shot)], check=True)
                wide, _, at = pixels(shot)
                scale = wide / WIDE
                got = ["".join(at(int(x * scale), int(y * scale)) for x in range(STEP // 2, WIDE, STEP))
                       for y in range(STEP // 2, HIGH, STEP)]
                if got == want.get(which):
                    good += 1
                    continue
                bad += 1
                print(f"不对：{which}\n  真 Windows  这里")
                for theirs, ours in zip(want.get(which, []), got):
                    print(f"  {theirs}  {ours}{'' if theirs == ours else '  ←'}")
            run.stdin.write(b"\n")
            run.stdin.flush()
        code = run.wait(timeout=20)
    finally:
        if run.poll() is None:
            run.kill()
    print(f"对 {good}，不对 {bad}，退出码 {code}，截图在 {shots}")
    sys.exit(bool(bad or code or good != len(want)))


if __name__ == "__main__":
    main()
