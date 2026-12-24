# SPDX-License-Identifier: MIT
"""一帧里每一趟（每个渲染过程、每次计算、每次拷贝）在显卡上花多久：读交完记录旁边的 .times。

先让它记：往 <交完记录>.ctl 里写一行 `passes 30`（接下来 30 帧，计算照平时那样一串一串地跑）或 `time 30`（每次计算拆开各记各的）。
记的时候每一趟单独交，画面会慢，帧率不能拿来说。用法（python3 -I 跑）：

  passes.py who <.times> [几行，默认 30]                每帧的时间花在哪几趟上，从多到少：种类、画布多大、哪几个着色器
  passes.py frame <.times> [第几帧，默认 0] [微秒，默认 900]  一帧的时间线：超过这么久的那几趟，连同前后几趟，看它和谁叠着、前面空了多久
  passes.py compare <文件夹> <名>… [--rows 12]           几种跑法比（game-drive/ab.sh --passes 存的 <名>.<第几轮>.times），差得多的排前面

叠着跑的几趟平摊那段时间，不算给先开始的那个：54×30 的小画布看着每帧要 1.4 毫秒，其实是排上了队、在等旁边的全屏计算（手册 v5-89）。
种类：R 渲染、C 计算、B 拷贝、O 别的（只有屏障、时间戳的也算）。着色器名字和 KEAINIE_D3D12_DUMP 存下来的文件名一样。
"""
import collections
import os
import statistics
import sys


def read(path):
    """一帧一个表，每趟（起、止、种类、画布、里面有什么），时间是微秒"""
    frames = [[]]
    with open(path, encoding="utf-8", errors="replace") as log:
        for line in log:
            p = line.split()
            if p[:1] == ["帧"]:
                frames.append([])
                continue
            try:
                frames[-1].append((float(p[0]), float(p[1]), p[2], p[3], " ".join(p[5:])))
            except (ValueError, IndexError):
                pass  # 正在写的最后一行
    # 头尾两帧常常只记到一半，加载画面混进来的也只有几趟：比平常少一半以上的不算
    usual = statistics.median([len(f) for f in frames if f] or [0])
    return [sorted(f) for f in frames if len(f) * 2 > usual]


def shares(frame):
    """每一趟平摊到多少，和这一帧显卡一共忙多少"""
    events = sorted([(one[0], 1, i) for i, one in enumerate(frame)] + [(one[1], 0, i) for i, one in enumerate(frame)])
    running, got, busy, last = set(), [0.0] * len(frame), 0.0, None
    for at, begins, i in events:
        if running and at > last:
            for j in running:
                got[j] += (at - last) / len(running)
            busy += at - last
        last = at
        running.add(i) if begins else running.discard(i)
    return got, busy


def name(one):
    """同一趟在各帧里认成一个：渲染看画布和头一条画的两个着色器，计算看头一个着色器"""
    _, _, kind, size, inside = one
    first = inside.split(" ")[0].split(",")
    return (kind, "", ",".join(first[1:2])) if kind[0] == "C" else (kind, size if kind[0] == "R" else "", ",".join(first[1:3]))


def who(path, rows):
    frames = read(path)
    if not frames:
        sys.exit("里面没有一整帧")
    spent, times, kinds, total = collections.Counter(), collections.Counter(), collections.Counter(), 0
    for frame in frames:
        got, busy = shares(frame)
        total += busy
        for one, share in zip(frame, got):
            spent[name(one)] += share
            times[name(one)] += 1
            kinds[one[2]] += share
    n = len(frames)
    print(f"{n} 帧，每帧 {total / n / 1000:.2f} 毫秒；" + " ".join(f"{k} {v / n / 1000:.2f}" for k, v in kinds.most_common()))
    for key, share in spent.most_common(rows):
        print(f"{share / n / 1000:6.2f} 毫秒 每帧 {times[key] / n:5.1f} 趟 ", *key)


def frame(path, which, over):
    frames = read(path)
    if not -len(frames) <= which < len(frames):
        sys.exit(f"只有 {len(frames)} 帧")
    one = frames[which]
    got, busy = shares(one)
    start, end = one[0][0], one[0][0]
    print(f"{len(frames)} 帧里的第 {which} 帧：{len(one)} 趟，从头到尾 {(max(p[1] for p in one) - start) / 1000:.2f} 毫秒，显卡忙 {busy / 1000:.2f}")
    show = {j for i, p in enumerate(one) if p[1] - p[0] > over for j in range(i - 3, i + 7)}
    last = -1
    for i, (a, b, kind, size, inside) in enumerate(one):
        idle, end = max(0, a - end), max(end, b)
        if i not in show:
            continue
        if i != last + 1:
            print("…")
        last = i
        print(f"{i:5} {a - start:7.0f}–{b - start:<7.0f} 长 {b - a:6.0f} 平摊 {got[i]:6.0f}{f' 前面空 {idle:.0f}' if idle > 0 else ''}  {kind} {size} {inside[:60]}")


def compare(folder, names, rows):
    totals, passes = {}, {}
    for version in names:
        files = [f for f in sorted(os.listdir(folder)) if f.endswith(".times") and f.rsplit(".", 2)[0] == version]
        frames = [frame for f in files for frame in read(os.path.join(folder, f))]
        if not frames:
            sys.exit(f"{folder} 里没有 {version} 的一整帧")
        totals[version], passes[version] = [], collections.defaultdict(list)
        for i, frame in enumerate(frames):
            got, busy = shares(frame)
            totals[version].append(busy)
            for one, share in zip(frame, got):
                mine = passes[version][name(one)]
                mine.extend([0.0] * (i + 1 - len(mine)))  # 这一趟没出现的那些帧算 0
                mine[i] += share
        for mine in passes[version].values():
            mine.extend([0.0] * (len(frames) - len(mine)))
    middle = {v: {k: statistics.median(mine) for k, mine in passes[v].items()} for v in names}
    keys = {k for v in names for k in middle[v]}
    spread = {k: max(middle[v].get(k, 0) for v in names) - min(middle[v].get(k, 0) for v in names) for k in keys}
    print("每帧的中位数，毫秒".ljust(44) + "".join(f"{v:>12}" for v in names))
    print("显卡一共忙".ljust(48) + "".join(f"{statistics.median(totals[v]) / 1000:12.2f}" for v in names))
    print("量了几帧".ljust(49) + "".join(f"{len(totals[v]):12}" for v in names))
    for k in sorted(keys, key=lambda k: -spread[k])[:rows]:
        print(" ".join(k)[:52].ljust(53) + "".join(f"{middle[v].get(k, 0) / 1000:12.2f}" for v in names))


args = sys.argv[1:]
rows = 12
if "--rows" in args:
    at = args.index("--rows")
    rows = int(args[at + 1])
    del args[at : at + 2]
if args[:1] == ["who"] and len(args) in (2, 3):
    who(args[1], int(args[2]) if len(args) > 2 else 30)
elif args[:1] == ["frame"] and len(args) in (2, 3, 4):
    frame(args[1], int(args[2]) if len(args) > 2 else 0, float(args[3]) if len(args) > 3 else 900)
elif args[:1] == ["compare"] and len(args) >= 3:
    compare(args[1], args[2:], rows)
else:
    sys.exit(__doc__)
