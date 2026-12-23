# SPDX-License-Identifier: MIT
# -*- coding: utf-8 -*-
"""colors.py <帧文件夹> <真 Windows 的答案文件> <popup 的参数串>
record 录下来的帧里，先找画好的小窗口（红块）的正中，再看那一块一段一段是什么颜色，一回一回和真 Windows 答的比：
  一、这一回弹出来，第一张画面到之前露过哪几种颜色（底下的黄窗口不算）；
  二、红的画面站住了（少说 60 毫秒，程序画完等 100 毫秒）；swap、park、mini 还要有一段站得住的蓝；
  三、红和蓝之间不许黑。露出窗口的底色（深灰、浅灰，看系统外观）是还没修的（B130），照样算对，但说一声。
一样答「对」，不一样把整串颜色打出来、退出码 1。"""
import os
import re
import subprocess
import sys

W, H = 480, 270
NAMES = (((255, 0, 0), "红"), ((0, 255, 0), "绿"), ((0, 0, 0), "黑"), ((255, 255, 0), "黄"), ((0, 0, 255), "蓝"), ((255, 0, 255), "没有窗口"))
WORDS = {"0000ff": "红", "00ff00": "绿", "000000": "黑", "00ffff": "黄", "ff0000": "蓝"}  # 答案里是 bbggrr
STANDS, FLASH = 60, 40  # 毫秒


def name(c):
    for want, n in NAMES:
        if sum(abs(a - b) for a, b in zip(c, want)) < 60:
            return n
    return "%02x%02x%02x" % c


def answers(path, args):
    """真 Windows：每一回的颜色次序。"""
    turns, on = [], False
    for line in open(path, encoding="utf-8"):
        if line.startswith("答 == "):
            on = line[5:].strip() == args
        elif on and re.match(r"答 (show|draw) ", line):
            turns.append([WORDS.get(c, c) for c in re.findall(r" \d+=([0-9a-f]{6})", line)])
    return turns


def before(colors):
    """第一张画面以前露过的颜色。"""
    return set(colors[:colors.index("红")]) - {"黄"} if "红" in colors else None


def frames(folder):
    names = sorted(n for n in os.listdir(folder) if n.endswith(".jpg"))
    if not names:
        return [], []
    data = b"".join(open(os.path.join(folder, n), "rb").read() for n in names)
    raw = subprocess.run(["ffmpeg", "-v", "error", "-f", "image2pipe", "-c:v", "mjpeg", "-i", "-", "-vf",
                          f"scale={W}:{H}:flags=neighbor,format=rgb24", "-f", "rawvideo", "-"], input=data, capture_output=True, check=True).stdout
    size = W * H * 3
    return [int(n[:-4]) for n in names], [raw[i * size:(i + 1) * size] for i in range(len(raw) // size)]


def spots(pictures, at):
    """正中 9×9 那一块里最多的颜色。"""
    x, y = at % W, at // W
    for f in pictures:
        cells = [tuple(f[(yy * W + xx) * 3:(yy * W + xx) * 3 + 3]) for yy in range(y - 4, y + 5) for xx in range(x - 4, x + 5)]
        yield max(set(cells), key=cells.count)


def main():
    folder, path, args = sys.argv[1:4]
    want = answers(path, args)
    if len(want) != int(args.split()[2]) or any("红" not in turn for turn in want):
        return f"答案文件里「{args}」不全，重新问：run.sh ask"
    times, pictures = frames(folder)

    def red(f):
        return [i // 3 for i in range(0, W * H * 3, 3) if f[i] > 200 and f[i + 1] < 40 and f[i + 2] < 40]
    cells = next((c for c in map(red, pictures) if len(c) > 500), None)
    if not cells:
        return "从来没画出红的"
    at = sum(c // W for c in cells) // len(cells) * W + sum(c % W for c in cells) // len(cells)
    runs = []  # [颜色, 从第几毫秒, 到第几毫秒]
    for t, c in zip(times, map(name, spots(pictures, at))):
        if runs:
            runs[-1][2] = t
        if not runs or runs[-1][0] != c:
            runs.append([c, t, t])
    trace = " ".join(f"{t}={c}" for c, t, _ in runs)[:700]
    while runs and runs[0][0] == "没有窗口":
        runs.pop(0)
    if not runs or runs[0][0] != "黄":
        return f"录晚了，没录到开头：{trace}"
    # 一回一回分开：红的又开头就是新的一回，从它前面最后一段黄算起
    turns, now = [], []
    for run in runs:
        if run[0] == "红" and any(r[0] == "红" for r in now):
            cut = max((i for i, r in enumerate(now) if r[0] == "黄"), default=len(now) - 1)
            turns.append(now[:cut + 1])
            now = now[cut:]
        now.append(run)
    turns.append(now)
    if len(turns) != len(want):
        return f"红的画面出来 {len(turns)} 回，该是 {len(want)}：{trace}"
    wrong, known = [], set()
    second = re.search("swap|park|mini", args)
    for n, (ours, real) in enumerate(zip(turns, want)):
        got, right = before([r[0] for r in ours]), before(real)
        if got != right:
            wrong.append(f"第 {n} 回第一张画面以前露出 {'、'.join(sorted(got)) or '底下的窗口'}，真 Windows 是 {'、'.join(sorted(right)) or '底下的窗口'}")
        start = [r[0] for r in ours].index("红")
        if ours[start][2] - ours[start][1] < STANDS:
            wrong.append(f"第 {n} 回红的只站了 {ours[start][2] - ours[start][1]} 毫秒")
        if second:
            end = next((i for i, r in enumerate(ours) if i > start and r[0] == "蓝"), None)
            if end is None or ours[end][2] - ours[end][1] < STANDS:
                wrong.append(f"第 {n} 回第二张（蓝的）没站住")
                continue
            for c, a, b in ours[start:end]:
                if c == "黑":
                    wrong.append(f"第 {n} 回换画面的当口黑了 {b - a} 毫秒")
                elif c not in ("红", "黄", "绿") and b - a >= FLASH:
                    known.add(c)
    if wrong:
        return "；".join(wrong) + "：" + trace
    if known:
        print(f"对（换画面的当口露出窗口的底色 {'、'.join(sorted(known))}，B130）")
        sys.exit(0)
    return None


bad = main()
print(bad or "对")
sys.exit(1 if bad else 0)
