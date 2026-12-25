#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# 做 AAC 小测试声音（正弦波、扫频、方波、咔嗒声，都是现算的）：aac_streams.py。出 streams/aac_<名>.adts 和 streams/aac.h（有哪几条）。
# 要 ffmpeg（自带的 aac 编码器编 AAC-LC）和 macOS 的 afconvert（编 HE-AAC，ffmpeg 自己的编码器编不出来）。改了参数才要重跑，跑完答案要重新问。
import os, subprocess, tempfile

here = os.path.join(os.path.dirname(os.path.abspath(__file__)), "streams")


def tones(*hz):
    """一个声道一个音，好认哪个声道去了哪"""
    return "|".join("0.4*sin(2*PI*%d*t)" % one for one in hz)


SWEEP = "0.4*sin(2*PI*(100*t+12000*t*t))|0.4*sin(2*PI*(9000*t-9000*t*t))"
SIX = tones(300, 500, 700, 60, 1100, 1300) # 次序是 FL FR FC LFE BL BR；低音那个只有 60 赫兹过得去
# 名字、采样率、声道的摆法、几帧、声音、码率、编码器另外的参数（噪声替代各家解出来的噪声不一样，除了 noise 都关掉）
QUIET = ["-aac_pns", "0"]
KINDS = [
    ("mono", 44100, "mono", 16, tones(440), "64k", QUIET),
    ("stereo", 44100, "stereo", 24, tones(440, 1000), "128k", QUIET),
    ("sweep", 48000, "stereo", 24, SWEEP, "192k", QUIET),
    ("clicks", 48000, "stereo", 20, "0.8*lt(mod(n,3000),3)|0.8*lt(mod(n+1500,3000),3)*sin(n)", "192k", QUIET), # 短窗
    ("loud", 48000, "stereo", 10, "1.0*sgn(sin(2*PI*330*t))|1.0*sgn(sin(2*PI*500*t))", "256k", QUIET), # 解出来超过满幅
    ("noise", 48000, "stereo", 24, "0.3*(random(0)*2-1)|0.3*(random(1)*2-1)", "64k", []),
    ("three", 48000, "3.0", 8, tones(300, 500, 700), "192k", QUIET),
    ("four", 48000, "4.0", 8, tones(300, 500, 700, 900), "256k", QUIET),
    ("five", 48000, "5.0", 8, tones(300, 500, 700, 1100, 1300), "320k", QUIET),
    ("six", 48000, "5.1", 16, SIX, "384k", QUIET),
    ("eight", 48000, "7.1(wide)", 8, SIX + "|" + tones(1700, 1900), "512k", QUIET),
]
KINDS += [("r%d" % rate, rate, "mono", 6, tones(440), "%dk" % max(16, rate // 1000 * 2), QUIET) for rate in (7350, 8000, 11025, 12000, 16000, 22050, 24000, 32000, 48000, 64000, 88200, 96000)]
# HE-AAC：流里只写了一半的采样率（隐式的）。v2 的核心是单声道
HE = [("he", 44100, 2, "aach", 64000, 24), ("he_mono", 48000, 1, "aach", 32000, 16), ("he2", 44100, 2, "aacp", 32000, 24), ("he_six", 48000, 6, "aach", 160000, 12)]


def frames(data):
    """ADTS 一帧一帧切开（ISO/IEC 13818-7 的 6.2）"""
    at, out = 0, []
    while at < len(data):
        assert data[at] == 0xFF and data[at + 1] & 0xF6 == 0xF0, "不是 ADTS"
        size = (data[at + 3] & 3) << 11 | data[at + 4] << 3 | data[at + 5] >> 5
        out.append(data[at:at + size])
        at += size
    return out


def run(*args):
    subprocess.run(args, check=True)


names = []
with tempfile.TemporaryDirectory() as work:
    for name, rate, layout, count, sound, bits, more in KINDS:
        made = os.path.join(work, name + ".adts")
        run("ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "aevalsrc=%s:s=%d:c=%s" % (sound.replace(",", "\\,"), rate, layout), "-t", str((count + 2) * 1024 / rate), "-c:a", "aac", "-b:a", bits, "-fflags", "+bitexact",
            "-flags:a", "+bitexact", *more, "-f", "adts", made)
        names.append((name, made, count))
    for name, rate, channels, kind, bits, count in HE:
        wave, made = os.path.join(work, name + ".wav"), os.path.join(work, name + ".adts")
        sound = {1: tones(440), 2: tones(440, 1000), 6: SIX}[channels]
        run("ffmpeg", "-v", "error", "-y", "-f", "lavfi", "-i", "aevalsrc=%s:s=%d:c=%s" % (sound, rate, {1: "mono", 2: "stereo", 6: "5.1"}[channels]), "-t", str((count + 4) * 2048 / rate), wave)
        run("afconvert", "-f", "adts", "-d", kind, "-b", str(bits), *(["-l", "MPEG_5_1_D"] if channels == 6 else []), wave, made)
        names.append((name, made, count))
    for name, made, count in names:
        cut = frames(open(made, "rb").read())
        assert len(cut) >= count, (name, len(cut))
        open(os.path.join(here, "aac_%s.adts" % name), "wb").write(b"".join(cut[:count]))
        print(name, count, "帧", sum(map(len, cut[:count])), "字节")
with open(os.path.join(here, "aac.h"), "w") as out:
    out.write("// aac_streams.py 做的\n#define AACS(X) \\\n" + " \\\n".join("    X(%s)" % name for name, _, _ in names) + "\n")
