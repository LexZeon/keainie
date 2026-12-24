# SPDX-License-Identifier: MIT
"""从交完记录（KEAINIE_D3D12_SUBMIT_LOG）里看每个命令缓冲：编了多久、显卡空着在等谁、两段比哪一种变慢了。先用 frames.py 看是哪一段不对，再用这个。

用法（python3 -I 跑；时刻表同 frames.py：一行一个「毫秒 段名」，管到下一行；同名的几段合起来算。最后一行没有下一行，当 12 秒）：

  submits.py gaps <交完记录> <时刻表> [段名…]              显卡空着的时间拆成三份：程序还没交来、交来了还在编、编好了没开工；什么也没画没算的命令缓冲有多少
  submits.py encode <交完记录> <时刻表> [段名…]            处理器编一个命令缓冲要多久，按里面画了算了几条分档；每帧有多久在编（几条线程叠着的只算一次）
  submits.py between <交完记录> <时刻表> <前一段> <后一段>   哪一种命令缓冲的显卡时间变了。同一趟在各帧里靠「画、带索引、间接、算、网格画各几条」的大概数认

记录里用到的行：「交 号 画 几 带索引画 几 间接 几 算 几 网格画 几」「钟 号 开始编 交出去 显卡开始 显卡做完」「交帧 第几帧 同步 几时要的画布 等多久」，都是毫秒。
"""
import collections
import sys

KINDS = ("画", "带索引画", "间接", "算", "网格画")
Buffer = collections.namedtuple("Buffer", "came sent begin done what")  # 开始编、交出去、显卡开始、显卡做完、各画了几条


def count(words, kind):
    """「交」那一行里这一种有几条；网格画不是 0 时，后面一条一个方括号"""
    if kind not in words:
        return 0
    first = words[words.index(kind) + 1]
    return sum(word.startswith("[") for word in words) if first.startswith("[") else int(first)


def read_marks(path, wanted):
    with open(path, encoding="utf-8") as table:
        marks = [(float(a), b.strip()) for a, b in (line.split(" ", 1) for line in table if line.strip())]
    ends = [at for at, _ in marks[1:]] + [marks[-1][0] + 12000] if marks else []
    parts = collections.OrderedDict()
    for (start, name), end in zip(marks, ends):
        if not wanted or name in wanted:
            parts.setdefault(name, []).append((start, end))
    missing = [name for name in wanted if name not in parts]
    if missing or not parts:
        sys.exit("时刻表里没有：" + "、".join(missing or ["任何一段"]))
    return parts


def read(path, parts):
    """每一段里的命令缓冲和交了几帧。记录可以有几百兆，只留要的那几段"""
    buffers, frames, what = {name: [] for name in parts}, collections.Counter(), {}

    def inside(at):
        return [name for name, spans in parts.items() if any(a <= at < b for a, b in spans)]

    with open(path, encoding="utf-8", errors="replace") as log:
        for line in log:
            p = line.split()
            try:
                if p[:1] == ["交"]:
                    what[p[1]] = tuple(count(p, kind) for kind in KINDS)
                elif p[:1] == ["钟"]:
                    one = Buffer(*map(float, p[2:6]), what.pop(p[1], (0,) * len(KINDS)))
                    for name in inside(one.came):
                        buffers[name].append(one)
                elif p[:1] == ["交帧"]:
                    frames.update(inside(float(p[4])))
            except (ValueError, IndexError, TypeError):
                pass  # 正在写的最后一行
    for name in parts:
        if not buffers[name] or not frames[name]:
            sys.exit(f"记录里没有「{name}」那一段的帧")
        buffers[name].sort(key=lambda one: one.begin)
    return buffers, frames


def at(values, share):
    return values[min(len(values) - 1, int(len(values) * share))] if values else 0


def gaps(path, table, wanted):
    parts = read_marks(table, wanted)
    buffers, frames = read(path, parts)
    for name, spans in parts.items():
        seconds = sum(b - a for a, b in spans) / 1000
        away = encoding = ready = 0
        late, empty, empty_time = [], 0, 0
        for a, b in spans:
            end = None
            for one in buffers[name]:
                if not a <= one.came < b:
                    continue
                if end is not None and one.begin > end:
                    away += max(0, min(one.begin, one.came) - end)
                    encoding += max(0, min(one.begin, one.sent) - max(end, one.came))
                    left = max(0, one.begin - max(end, one.sent))
                    ready += left
                    if one.sent <= end:
                        late.append(left)  # 早就交了，前一个做完它还没接上
                end = max(end or 0, one.done)
        for one in buffers[name]:
            if not any(one.what):
                empty += 1
                empty_time += one.done - one.begin
        late.sort()
        total = away + encoding + ready
        print(f"{name}：{seconds:.1f} 秒 {frames[name]} 帧，一帧 {len(buffers[name]) / frames[name]:.0f} 个命令缓冲；"
              f"显卡每秒空着 {total / seconds:.0f} 毫秒：程序还没交来 {away / seconds:.0f}，还在编 {encoding / seconds:.0f}，编好了没开工 {ready / seconds:.0f}")
        print(f"    早就交了却没接上的缝每秒 {len(late) / seconds:.0f} 次，中位 {at(late, .5):.3f} 九成 {at(late, .9):.3f} 毫秒；"
              f"没画没算的一帧 {empty / frames[name]:.0f} 个，自己从头到尾合计每秒 {empty_time / seconds:.1f} 毫秒")


def encode(path, table, wanted):
    parts = read_marks(table, wanted)
    buffers, frames = read(path, parts)
    for name in parts:
        n, mine = frames[name], buffers[name]
        end = busy = 0
        for one in sorted(mine):
            busy += max(0, one.sent - max(one.came, end))
            end = max(end, one.sent)
        print(f"{name}：{n} 帧，一帧 {len(mine) / n:.1f} 个命令缓冲，有东西在编的时间每帧 {busy / n:.2f} 毫秒")
        for low, high in ((0, 1), (1, 8), (8, 32), (32, 128), (128, float("inf"))):
            took = sorted(one.sent - one.came for one in mine if low <= sum(one.what) < high)
            if took:
                print(f"    画、算 {low} 条起：一帧 {len(took) / n:5.1f} 个，编一个中位 {at(took, .5):.3f} 九成五 {at(took, .95):.3f}，一帧合计 {sum(took) / n:.2f} 毫秒")


def between(path, table, first, second):
    buffers, frames = read(path, read_marks(table, [first, second]))

    def rough(n):
        return next(low for low in (256, 64, 16, 4, 1, 0) if n >= low)

    def group(name):
        end, sums = 0, collections.defaultdict(lambda: [0.0, 0.0])
        for one in buffers[name]:
            mine = sums[tuple(rough(n) for n in one.what)]
            mine[0] += 1 / frames[name]
            mine[1] += max(0, one.done - max(one.begin, end)) / frames[name]
            end = max(end, one.done)
        return sums

    a, b = group(first), group(second)
    print("显卡每帧 " + "，".join(f"{name} {sum(v[1] for v in one.values()):.2f} 毫秒（{frames[name]} 帧）" for name, one in ((first, a), (second, b))))
    print("（" + "、".join(KINDS) + "）的大概数，每帧几个、几毫秒；差得多的在前")
    for key in sorted(set(a) | set(b), key=lambda k: -abs(b[k][1] - a[k][1]))[:18]:
        print(f"{str(key):26} {a[key][0]:6.2f} {a[key][1]:6.2f} → {b[key][0]:6.2f} {b[key][1]:6.2f}   {b[key][1] - a[key][1]:+.2f}")


args = sys.argv[1:]
if args[:1] == ["gaps"] and len(args) >= 3:
    gaps(args[1], args[2], args[3:])
elif args[:1] == ["encode"] and len(args) >= 3:
    encode(args[1], args[2], args[3:])
elif args[:1] == ["between"] and len(args) == 5:
    between(*args[1:])
else:
    sys.exit(__doc__)
