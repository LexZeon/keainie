# SPDX-License-Identifier: MIT
# 读交完记录（base/d3d12 的 KEAINIE_D3D12_SUBMIT_LOG），按时间分段说每一帧花在哪：帧率、两次上屏隔多久、停顿、每帧显卡忙多少、空着在等谁。
#   python3 -I tools/gpu-health/frames.py <交完记录> [时刻表]
# 时刻表一行一个「毫秒 名字」，毫秒是开机以来的（CLOCK_UPTIME_RAW），一行管到下一行为止；同名的几段最后合起来再打一行。不给就整份当一段。
# 记录里用到的三种行：「钟 号 开始编 交出去 显卡开始 显卡做完」「交帧 第几帧 同步 什么时候要的画布 等画布多久」「上屏 第几帧 时刻」，都是毫秒。
import collections, sys

PAUSE = 60  # 两次交帧隔得比这久（毫秒）算停顿


def at(values, share):
    values = sorted(values)
    return values[min(len(values) - 1, int(len(values) * share))] if values else 0


def spread(values):
    return '中位 %.1f 九成五 %.1f 最长 %.0f' % (at(values, .5), at(values, .95), max(values, default=0))


def gaps(times):
    return [b - a for a, b in zip(times, times[1:])]


if len(sys.argv) not in (2, 3):
    sys.exit('用法：frames.py <交完记录> [时刻表]')
work, frames, shown = [], [], {}
with open(sys.argv[1], encoding='utf-8', errors='replace') as log:
    for line in log:
        p = line.split()
        try:
            if p[:1] == ['钟']:
                work.append(tuple(map(float, p[4:6] + p[2:4])))  # 显卡开始、做完、开始编、交出去
            elif p[:1] == ['交帧']:
                frames.append((float(p[4]), float(p[5]), int(p[1])))
            elif p[:1] == ['上屏']:
                shown[int(p[1])] = float(p[2])
        except (ValueError, IndexError):
            pass  # 正在写的最后一行
work.sort(), frames.sort()
if not frames:
    sys.exit('记录里没有交过帧')
if len(sys.argv) == 3:
    with open(sys.argv[2], encoding='utf-8') as table:
        marks = [(float(a), b.strip()) for a, b in (line.split(' ', 1) for line in table if line.strip())]
    parts = [(a, b, name) for (a, name), (b, _) in zip(marks, marks[1:])]
else:
    parts = [(frames[0][0], frames[-1][0], '全部')]
together = collections.defaultdict(lambda: [0, 0, 0])  # 名字 -> 毫秒、帧数、显卡忙
for start, stop, name in parts:
    mine = [f for f in frames if start <= f[0] < stop]
    if len(mine) < 5:
        continue
    length, n = stop - start, len(mine)
    lit = sorted(shown[k] for _, _, k in mine if shown.get(k, 0) > 0)
    print('%s：%.1f 秒 %.1f 帧/秒；上屏间隔 %s；等画布 %s' % (name, length / 1000, n / length * 1000, spread(gaps(lit)), spread([f[1] for f in mine])))
    busy = late = 0  # 显卡忙；空着而且下一条命令还没交出来（等处理器）。剩下的是交了没接上
    end, here = start, [w for w in work if start <= w[0] < stop]
    for begin, done, _, sent in here:
        if begin > end:
            late += min(begin - end, max(0, sent - end))
        busy += max(0, done - max(begin, end))
        end = max(end, done)
    if here:
        print('    显卡每帧忙 %.2f 毫秒，空 %.2f（等处理器交 %.2f）；%.0f 个命令缓冲，编它们 %.1f 毫秒' % (
            busy / n, max(0, length - busy) / n, late / n, len(here) / n, sum(w[3] - w[2] for w in here) / n))
    long = [(round(a[0] - start), round(b[0] - a[0])) for a, b in zip(mine, mine[1:]) if b[0] - a[0] > PAUSE]
    if long:
        print('    超过 %d 毫秒的停顿 %d 次，共 %d 毫秒（第几毫秒，多长）：%s' % (PAUSE, len(long), sum(g for _, g in long), long[:14]))
    for i, value in enumerate((length, n, busy)):
        together[name][i] += value
for name, (length, n, busy) in together.items():
    if sum(part[2] == name for part in parts) > 1:
        print('合起来 %s：%.1f 帧/秒，显卡每帧忙 %.2f 毫秒' % (name, n / length * 1000, busy / n))
