#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# 做 H.264 小测试视频（画面是 ffmpeg 自己画的测试图）：streams.py。出 streams/<名>.h264 和 streams/streams.h（每个访问单元从哪起、
# 该在什么时候放）。要 ffmpeg（带 libx264）。改了参数才要重跑，跑完答案要重新问。
import json, os, subprocess

here = os.path.join(os.path.dirname(os.path.abspath(__file__)), "streams")
# 名字、宽、高、帧率、几帧、像素格式、x264 的参数。帧率、色彩这些写在流里（VUI）
KINDS = [
    ("tiny", 64, 48, "25", 4, "yuv420p", "bframes=0:keyint=250", []),
    ("plain", 80, 64, "25", 8, "yuv420p", "bframes=0:keyint=250:ref=1", ["-profile:v", "baseline"]),
    ("order", 96, 80, "25", 14, "yuv420p", "bframes=2:b-adapt=0:keyint=250:ref=3", []),
    ("crop", 100, 58, "30000/1001", 7, "yuv420p", "bframes=1:b-adapt=0:keyint=250", ["-vf", "setsar=4/3", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"]),
    ("full", 64, 64, "25", 5, "yuvj420p", "bframes=0:keyint=250", []),
    ("gray", 64, 64, "25", 4, "gray", "bframes=0:keyint=250", []),
    ("lace", 64, 64, "25", 6, "yuv420p", "bframes=0:keyint=250:tff=1", ["-flags", "+ildct+ilme"]),
    ("keys", 64, 64, "50", 9, "yuv420p", "bframes=1:b-adapt=0:keyint=3:scenecut=0", []), # 每三帧一个关键帧
    ("deep", 160, 128, "24", 20, "yuv420p", "bframes=7:b-adapt=0:b-pyramid=normal:keyint=250:ref=8", []), # 要攒好几帧才能排出次序
    ("slices", 96, 80, "25", 6, "yuv420p", "bframes=1:b-adapt=0:keyint=250:slices=4", []), # 一幅四片
    ("open", 96, 80, "25", 18, "yuv420p", "bframes=2:b-adapt=0:keyint=6:min-keyint=1:scenecut=0:open-gop=1", []), # 关键帧不是 IDR，前面放的 B 靠上一组
    ("refresh", 96, 80, "25", 30, "yuv420p", "bframes=0:keyint=8:intra-refresh=1", []), # 没有关键帧，一条条刷新
]
KINDS += [("square", 80, 64, "25", 4, "yuv420p", "bframes=0:keyint=250:ref=1", ["-vf", "setsar=0"])] # 没说像素宽高比
SEI = ["open", "refresh"] # 留着 SEI：里头有恢复点
PARTS = [ # 只拿来拼下面几条，自己不留
    ("one", 96, 80, "25", 5, "yuv420p", "bframes=1:b-adapt=0:keyint=250:ref=1:cabac=1", ["-profile:v", "main"]),
    ("two", 96, 80, "25", 5, "yuv420p", "bframes=1:b-adapt=0:keyint=250:ref=4:cabac=0", ["-profile:v", "main"]),
    ("sparse", 96, 80, "25", 15, "yuv420p", "bframes=1:b-adapt=0:b-pyramid=none:keyint=250:ref=1:cabac=0:weightp=0", ["-profile:v", "main"]),
]
KINDS += [("matrix_" + name, 64, 64, "25", 3, "yuv420p", "bframes=0:keyint=250", ["-colorspace", name]) for name in ("smpte170m", "bt470bg", "smpte240m", "bt2020nc", "fcc")]
SWITCH = ["plain", "order", "full"] # 一个接一个：半路换大小


def run(*args):
    return subprocess.run(args, check=True, stdout=subprocess.PIPE).stdout


def units(data):
    """按访问单元切开：每个从 AUD（9 号）起"""
    starts, at = [], 0
    while (at := data.find(b"\0\0\1", at)) >= 0:
        if data[at + 3] & 31 == 9: starts.append(at - 1 if at and not data[at - 1] else at)
        at += 3
    return starts + [len(data)]


class Bits:
    """一个单元里的位：去掉防撞的 03 再读，写回去时补上"""

    def __init__(self, unit):
        raw = bytearray()
        for one in unit:
            if len(raw) >= 2 and not raw[-1] and not raw[-2] and one == 3 and not getattr(self, "skipped", False): self.skipped = True
            else: raw.append(one); self.skipped = False
        self.text, self.at = "".join(format(one, "08b") for one in raw), 0

    def u(self, n):
        self.at += n
        return int(self.text[self.at - n:self.at], 2)

    def ue(self):
        zeros = self.text.index("1", self.at) - self.at
        self.at += zeros
        return self.u(zeros + 1) - 1

    def se(self):
        k = self.ue()
        return (k + 1) // 2 if k % 2 else -(k // 2)

    def put(self, start, bits):
        """从 start 到现在读到的地方，换成 bits"""
        self.text, self.at = self.text[:start] + bits + self.text[self.at:], start + len(bits)

    def unit(self):
        text = self.text.rstrip("0") # 末尾那个 1 后面补齐
        text += "0" * (-len(text) % 8)
        out = bytearray()
        for one in (int(text[i:i + 8], 2) for i in range(0, len(text), 8)):
            if len(out) >= 2 and not out[-1] and not out[-2] and one <= 3: out.append(3)
            out.append(one)
        return bytes(out)


def ue(k): return "0" * ((k + 1).bit_length() - 1) + format(k + 1, "b")


def se(k): return ue(2 * k - 1 if k > 0 else -2 * k)


def split(data):
    """一个个单元，不带起始码"""
    return [one.rstrip(b"\0") for one in data.split(b"\0\0\1")[1:]]


def join(all): return b"".join(b"\0\0\0\1" + one for one in all)


def other_pps(unit):
    """同一个编号，色差的量化参数偏 6：拿错了 PPS，解得下去，颜色不一样（起头的量化参数不能动，CABAC 靠它起步）"""
    b = Bits(unit)
    b.u(8), b.ue(), b.ue(), b.u(2)
    assert b.ue() == 0
    b.ue(), b.ue(), b.u(3), b.se(), b.se()
    start = b.at
    b.put(start, se(b.se() + 6))
    return b.unit()


def forget(unit, sps, number, order, now):
    """改一个 P 片的片头：第几号、第几个放；now 是这一幅做完把参考全扔掉（memory_management_control_operation 5）"""
    b, s = Bits(unit), Bits(sps)
    s.u(32), s.ue()
    number_bits = s.ue() + 4
    assert s.ue() == 0
    order_bits = s.ue() + 4
    order *= (1 << order_bits) * 3 // 8 # 步子放大，三幅就绕一圈：高位要自己往上加
    b.u(8), b.ue(), b.ue(), b.ue()
    start = b.at
    b.u(number_bits + order_bits)
    b.put(start, format(number % (1 << number_bits), "0%db" % number_bits) + format(order % (1 << order_bits), "0%db" % order_bits))
    if b.u(1): b.ue()
    assert b.u(1) == 0
    start = b.at
    assert b.u(1) == 0
    if now: b.put(start, "1" + ue(5) + ue(0))
    return b.unit()


made = {}
for name, wide, high, rate, count, pixels, tune, more in KINDS + PARTS:
    path = os.path.join(here, name)
    source = "testsrc2=size=%dx%d:rate=%s" % (wide, high, rate)
    # 不要 x264 自己那段说明（SEI），不分多线程：每次编出来一样
    run("ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", source, "-frames:v", str(count), "-pix_fmt", pixels, "-c:v", "libx264", "-preset", "slow", "-crf", "30",
        "-x264-params", tune + ":threads=1:aud=1:info=0", *more, *([] if name in SEI else ["-bsf:v", "filter_units=remove_types=6"]), "-f", "mp4", path + ".mp4")
    packets = json.loads(run("ffprobe", "-v", "error", "-show_packets", "-of", "json", path + ".mp4"))["packets"]
    run("ffmpeg", "-v", "error", "-y", "-i", path + ".mp4", "-c", "copy", "-bsf:v", "h264_mp4toannexb", "-f", "h264", path + ".h264")
    os.remove(path + ".mp4")
    order = sorted(int(p["pts"]) for p in packets)
    data = open(path + ".h264", "rb").read()
    cut = units(data)
    assert len(cut) == count + 1, (name, len(cut))
    made[name] = (cut, [order.index(int(p["pts"])) for p in packets])
data, cut, shown, before = b"", [], [], 0
for name in SWITCH:
    one = open(os.path.join(here, name + ".h264"), "rb").read()
    cut += [len(data) + c for c in made[name][0][:-1]]
    shown += [before + k for k in made[name][1]]
    data, before = data + one, before + len(made[name][1])
open(os.path.join(here, "switch.h264"), "wb").write(data)
made["switch"] = (cut + [len(data)], shown)


def keep(name, data, shown=None):
    open(os.path.join(here, name + ".h264"), "wb").write(data)
    cut = units(data)
    made[name] = (cut, shown or list(range(len(cut) - 1)))


def take(name):
    path = os.path.join(here, name + ".h264")
    data = open(path, "rb").read()
    os.remove(path)
    return data, made.pop(name)


# 大小一样、参数集不一样的三段：SPS、PPS 的编号都是 0，里头不同
(one, (_, first)), (two, (_, second)) = take("one"), take("two")
keep("sets", one + two + one, first + [5 + k for k in second] + [10 + k for k in first])
# 半路（不在关键帧上）换 PPS，后来又换回去
data = open(os.path.join(here, "order.h264"), "rb").read()
pps, count, out = next(one for one in split(data) if one[0] & 31 == 8), 0, []
for one in split(data):
    out.append(one)
    if one[0] & 31 == 9: count += 1
    if one[0] & 31 == 9 and count in (5, 10): out.append(other_pps(pps) if count == 5 else pps)
keep("pps", join(out), made["order"][1])
# 第 4 幅做完把参考全扔掉，号和次序都从头数；不当参考的 B 都去掉
data, _ = take("sparse")
sps, count, out = next(one for one in split(data) if one[0] & 31 == 7), 0, []
for group in b"\0\0\1".join([b""] + split(data)).split(b"\0\0\1\x09")[1:]:
    parts = split(b"\0\0\1\x09" + group)
    if not parts[-1][0] >> 5: continue
    if count: parts[-1] = forget(parts[-1], sps, count - 4 if count > 4 else count, count - 4 if count > 4 else count, count == 4)
    out, count = out + parts, count + 1
keep("forget", join(out))
# 恢复点前面也放一份参数集：从那里给起才放得了
for name in SEI:
    data = open(os.path.join(here, name + ".h264"), "rb").read()
    heads, out = [one for one in split(data) if one[0] & 31 in (7, 8)][:2], []
    for one in split(data):
        if one[0] & 31 == 6 and not out: continue # ffmpeg 把头一个放到了最前面，IDR 用不着它
        if one[0] & 31 == 6: out += heads
        out.append(one)
    keep(name, join(out), made[name][1])
# 每一片前面加一个前缀单元（14 号，SVC 的基本层就是这样），不会 SVC 的该当没看见
data, out = open(os.path.join(here, "slices.h264"), "rb").read(), []
for one in split(data):
    if one[0] & 31 in (1, 5): out.append(bytes([one[0] & 0x60 | 14, 0xc0 if one[0] & 31 == 5 else 0x80, 0x80, 0x07, 0x20]))
    out.append(one)
keep("prefix", join(out), made["slices"][1])
# 多出来没人用的 PPS：1 到 255 号全占满；或者有一个说要分两组片
data = open(os.path.join(here, "plain.h264"), "rb").read()
def spare(more):
    out = []
    for one in split(data):
        out.append(one)
        if one[0] & 31 == 8: out += more
    return join(out)
def pps_as(number, groups=""):
    b = Bits(pps_of(data))
    b.u(8)
    start = b.at
    b.ue(), b.put(start, ue(number)), b.ue(), b.u(2)
    if groups:
        start = b.at
        b.ue(), b.put(start, groups)
    return b.unit()
def pps_of(data): return next(one for one in split(data) if one[0] & 31 == 8)
keep("spare", spare([pps_as(k) for k in range(1, 256)]))
keep("groups", spare([pps_as(1, ue(1) + ue(1))])) # 两组，散着分（第 1 种）
# 前一段写着 4:3，后一段没说
keep("aspects", open(os.path.join(here, "crop.h264"), "rb").read() + open(os.path.join(here, "square.h264"), "rb").read(), made["crop"][1] + [7 + k for k in made["square"][1]])
# 前一段是全范围的，后一段没说
keep("ranges", open(os.path.join(here, "full.h264"), "rb").read() + open(os.path.join(here, "square.h264"), "rb").read(), made["full"][1] + [5 + k for k in made["square"][1]])
# 一场一场编的（x264 不会）：自己拼，宏块都不压缩（I_PCM）。五幅 64×64，每一场是一个访问单元，头一场是 IDR
def fields():
    def nal(head, bits):
        b = Bits(bytes([head]))
        b.text += bits + "1"
        return b.unit()
    u = lambda v, n: format(v, "0%db" % n)
    sps = u(77, 8) + u(0, 8) + u(30, 8) + ue(0) + ue(0) + ue(2) + ue(1) + "0" + ue(3) + ue(1) + "0" + "0" + "1" + "0" + "0"
    pps = ue(0) + ue(0) + "0" + "0" + ue(0) + ue(0) + ue(0) + "0" + "00" + se(0) * 3 + "1" + "0" + "0"
    out = []
    for field in range(10):
        number, idr = field // 2, field == 0
        bits = ue(0) + ue(7) + ue(0) + u(number, 4) + "1" + u(field % 2, 1) + (ue(0) + "00" if idr else "0") + se(0) + ue(1)
        for block in range(8):
            bits += ue(25)
            bits += "0" * (-len(bits) % 8) # 单元头正好一个字节，不影响对齐
            bits += "".join(u(16 + (field * 23 + block * 11 + k * 3) % 200, 8) for k in range(256)) + "".join(u(64 + (field * 9 + block * 5 + k) % 128, 8) for k in range(128))
        out += [b"\x09\x10"] + ([nal(0x67, sps), nal(0x68, pps)] if idr else []) + [nal(0x65 if idr else 0x61, bits)]
    return join(out)
keep("fields", fields())
with open(os.path.join(here, "streams.h"), "w") as out:
    out.write("// 由 streams.py 生成：每个访问单元从哪起（最后一个是总长）、是第几个放的\n")
    for name, (cut, shown) in made.items():
        out.write("static const unsigned cut_%s[] = { %s };\nstatic const unsigned char shown_%s[] = { %s };\n" % (name, ", ".join(map(str, cut)), name, ", ".join(map(str, shown))))
    out.write("#define STREAMS(X) %s\n" % " ".join("X(%s)" % name for name in made))
print({name: (len(shown), cut[-1]) for name, (cut, shown) in made.items()})
