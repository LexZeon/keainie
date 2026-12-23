#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# 拿国际电联公开的 H.264 一致性测试流试解码器 Mac 那一半：conformance.py <放压缩包的文件夹> [名字里有的字]
# 文件夹里没有的先下（两组共约 3 GB，下过的不再下），每条解出来逐字节和包里的标准答案比。测完那个文件夹可以整个删掉。
# 测试流来自 https://www.itu.int/wftp3/av-arch/jvt-site/draft_conformance/ （ITU-T H.264.1），不进仓库。
import os, re, subprocess, sys, tempfile, urllib.request, zipfile
from concurrent.futures import ThreadPoolExecutor

SITE = "https://www.itu.int/wftp3/av-arch/jvt-site/draft_conformance/"
# 苹果的解码器不会的，也不在真 Windows 说会的三档（Baseline、Main、High 的 8 位 4:2:0）里
KNOWN = {
    r"^(FM1_BT|FM1_FT|FM2_SVA_C)": "宏块不按次序、片乱序来（FMO、ASO）",
    r"^(MR6|MR7|MR8)_BT|^(sp1|sp2)_bt": "Extended 档",
    r"^MR9_BT": "Main 档，苹果的解码器自己从第 10 幅起解错，换成软件解码也一样",
    r"^(FREXT\d_TANDBERG|Hi422|FREH10|Hi10)": "10 位或 4:2:2",
    r"^alphaconformance": "包里的答案把透明度另拆成一份，拼起来和 ffmpeg 解的一样",
}
folder, only = os.path.abspath(sys.argv[1]), sys.argv[2] if len(sys.argv) > 2 else ""
here = os.path.dirname(os.path.abspath(__file__))
media = os.path.join(here, "..", "..", "base", "media")


def fetch(url, path):
    if os.path.exists(path): return
    with urllib.request.urlopen(url, timeout=120) as got, open(path + ".part", "wb") as out:
        while piece := got.read(1 << 20): out.write(piece)
    os.replace(path + ".part", path)


def listed():
    for group in ("AVCv1", "FRExt"):
        page = urllib.request.urlopen(SITE + group + "/", timeout=60).read().decode("latin-1")
        for name in re.findall(r'HREF="[^"]*/([^"/]+\.zip)"', page, re.I):
            if only.lower() in name.lower(): yield SITE + group + "/" + name, os.path.join(folder, name)


def compare(path):
    """答 (一样没有, 说明)；None 是包里没有能比的答案"""
    try:
        pack = zipfile.ZipFile(path)
        if pack.testzip(): raise zipfile.BadZipFile
    except zipfile.BadZipFile: return False, "压缩包没下全，删掉重来：" + path
    files = [i for i in pack.infolist() if not i.is_dir()]
    streams = [i for i in files if i.filename.lower().rsplit(".", 1)[-1] in ("264", "avc", "26l", "jvt", "h264", "jsv", "bit", "bits")]
    answers = [i for i in files if i.filename.lower().endswith((".yuv", ".qcif", ".raw"))]
    if not streams or not answers: return None, "包里没有能比的答案"
    with tempfile.TemporaryDirectory(dir=folder) as work:
        stream = os.path.join(work, "stream")
        with open(stream, "wb") as out: out.write(pack.read(max(streams, key=lambda i: i.file_size)))
        said = ""
        for answer in sorted(answers, key=lambda i: -i.file_size)[:2]:
            run = subprocess.Popen([native, "出", stream], stdout=subprocess.PIPE)
            at = 0
            with pack.open(answer) as want:
                while True:
                    a = run.stdout.read(1 << 20)
                    b = want.read(len(a) or 1)
                    if a != b or not a: break
                    at += len(a)
            run.stdout.close()
            ended = run.wait()
            if a == b and not ended: return True, ""
            if a == b: return False, "画全对，可是收尾时崩了（%d）" % ended
            said = "从第 %d 个字节附近起不一样（标准答案共 %d 个）" % (at, answer.file_size)
        return False, said


os.makedirs(folder, exist_ok=True)
native = os.path.join(folder, "native")
subprocess.run(["clang++", "-std=c++17", "-O2", "-fobjc-arc", "-mmacosx-version-min=15.0", "-I", media, "-o", native, os.path.join(here, "native.mm"), os.path.join(media, "unix", "decode.mm"),
                *sum((["-framework", name] for name in ("VideoToolbox", "CoreMedia", "CoreVideo", "Foundation")), [])], check=True)
packs = sorted(listed(), key=lambda p: p[1].lower())
if not packs: sys.exit("一条都没找到：名字打错了，或者网页改了写法")
with ThreadPoolExecutor(8) as pool: list(pool.map(lambda p: fetch(*p), packs))
same = known = nothing = bad = 0
with ThreadPoolExecutor(4) as pool:
    for (_, path), (fine, said) in zip(packs, pool.map(lambda p: compare(p[1]), packs)):
        name = os.path.basename(path)[:-4]
        why = next((why for rule, why in KNOWN.items() if re.match(rule, name, re.I)), None)
        if fine: same += 1
        elif why: known += 1
        elif fine is None: nothing += 1; print("%s：%s" % (name, said))
        else: bad += 1; print("%s：%s" % (name, said))
print("%d 条一样，%d 条是知道不会的，%d 条没法比，%d 条不一样" % (same, known, nothing, bad))
sys.exit(bad != 0 or not same)
