#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# 故意弄坏 AAC 解码器，看考题（aac.cpp）抓不抓得到：break-aac.py <底座的程序> <运行时文件夹> <工作文件夹> [名字里有的字]
# 在拷出来的一份里弄，一次一处；两种位数的程序都在底座上跑，和真 Windows 的答案比。先跑一遍没弄坏的，两种位数都要全对。
# 最多四处一起跑（BREAK_AT_ONCE 改），一处约 15 秒。运行时只读不改：每一路用自己的克隆（APFS 的，盘上不多占），跑完就删。
import os, queue, shutil, subprocess, sys
from concurrent.futures import ThreadPoolExecutor

here = os.path.dirname(os.path.abspath(__file__))
root = os.path.abspath(os.path.join(here, "..", ".."))
if len(sys.argv) < 4: sys.exit("break-aac.py <底座的程序> <运行时文件夹> <工作文件夹> [名字里有的字]")
base, runtime, work = (os.path.abspath(one) for one in sys.argv[1:4])
only = sys.argv[4] if len(sys.argv) > 4 else ""
AT_ONCE = int(os.environ.get("BREAK_AT_ONCE", "4"))
HEAD, BRIDGE, UNIX, DLL = "base/media/aac.h", "base/media/kaud.h", "base/media/unix/aac.cpp", "base/media/pe/msauddecmft.cpp"
MADE = ("x86_64-windows/msauddecmft.dll", "i386-windows/msauddecmft.dll", "x86_64-unix/msauddecmft.so")
# 名字、文件、原来的、弄坏成的
PLACES = [
    ("声道次序：5.1 的低音和后面两个照 AAC 的次序", UNIX, "{ 1, 2, 0, 5, 3, 4 } };", "{ 1, 2, 0, 3, 4, 5 } };"),
    ("开头垫的：打开时不垫", UNIX, "    silence(*s);\n", ""),
    ("开头垫的：从头来时不垫", UNIX, "AudioConverterReset(s.converter);\n    silence(s);", "AudioConverterReset(s.converter);"),
    ("窗形：从头来以后总照正弦窗", UNIX, "if (a->bytes && a->frames) s.shape = aac::shape(data, a->bytes);", ""),
    ("窗形：头一个是单个声道的不认", HEAD, "if (id > 1) return 0;", "if (id != 1) return 0;"),
    ("坏帧：不补，当没给过", DLL, "if (!checked || !holding) return", "if (true) return"),
    ("坏帧：连着坏的不压响度", DLL, "patched && patched < most && i < all", "false && i < all"),
    ("坏帧：前一帧的后半截不接回来", UNIX, "frames = plain ? 0 : decode(s, data, bytes);", "frames = plain ? 0 : decode(s, data, bytes);\n    if (plain) s.lost = false;"),
    ("坏帧：补到头了以后还记着旧的后半截", UNIX, "if (frames) s.lost = false, remember(s, w.data, w.bytes());", "s.lost = !frames;"),
    ("坏帧：有 SBR 的里头一个声道也没有的也补", DLL, "bytes > 1 && aac::empty(frame, bytes)", "false"),
    ("坏帧：只有一个字节的也当没给过", DLL, "bytes > 1 && aac::empty", "aac::empty"),
    ("坏帧：填充后面的不接着看", HEAD, "if (r.short_of || id < 6) return false;", "if (r.short_of || id < 7) return false;"),
    ("时间：长度不四舍五入", DLL, "(frames * 10000000ll + out.rate / 2) / out.rate", "frames * 10000000ll / out.rate"),
    ("时间：带头的不算攒着的那半帧", DLL, "(holding || drained) + (synced && had)", "(holding || drained) + (synced && had && false)"),
    ("输出类型：挑的正好是流里那样也要重挑", DLL, " && heard.channels != out.channels)) return shut()", ")) return shut()"),
    ("输出类型：四声道的掩码只认列出来的那个", DLL, "mask != (channels == 4 ? 0x33 : shape.mask)", "mask != shape.mask"),
    ("断开：不带头的不标", DLL, "time = timed ? stamp : next, mark(now);", "time = timed ? stamp : next;"),
    ("断开：带头的不标", DLL, "data.skip(head.size), mark(now);", "data.skip(head.size);"),
    ("断开：写在头一帧上的就标头一份", DLL, "if (now != Kept) fresh->broken", "fresh->broken"),
    ("16 位：截断，不四舍五入", DLL, "(short)(full + (full < 0 ? -.5f : .5f))", "(short)full"),
    ("16 位：正好半格的往双数", DLL, "(short)(full + (full < 0 ? -.5f : .5f))", "(short)lrintf(full)"),
    ("16 位：满幅当 32767", DLL, "now[c] * 32768)", "now[c] * 32767)"),
    ("ADTS：带校验的头也当 7 个字节", HEAD, "out.head = data[1] & 1 ? 7 : 9", "out.head = 7"),
    ("ADTS：长度的高两位不要", HEAD, "out.size = (data[3] & 3u) << 11 | ", "out.size = "),
    ("32 位：约定里夹了一个跟着位数走的数", BRIDGE, "uint64_t stream;   /* 出；0 是开不了 */", "uintptr_t stream;"),
    ("32 位：2 GB 以上的地址带着符号扩", DLL, "return (uint64_t)(uintptr_t)p;", "return (uint64_t)(intptr_t)p;"),
    ("SBR：坏帧以后不把头补回来", UNIX, "if (s.lost) {", "if (false) {"),
    ("SBR：冲掉以后还记着头", UNIX, "fresh(s), forget(s);", "fresh(s), s.lost = !s.past.empty();"),
    ("SBR：没有 SBR 的好帧当成坏的", UNIX, "s.lost = true, frames = decode(s, data, bytes);", "s.lost = true;"),
    ("SBR：只看头一帧有没有", DLL, "if (turned(frame, bytes)) {", "if (!checked && turned(frame, bytes)) {"),
    ("SBR：带头的从有变成没有不认", DLL, "(kind != KAUD_LC && !headed)", "kind != KAUD_LC"),
    ("改挑几个声道：不重新和流里的对", DLL, "restart(), checked = false;", "restart();"),
    ("改挑几个声道：关了重开，忘了前面的窗形", DLL, "if (stream && !checked && known && differs()) return told", "if (stream && !checked && known && differs()) return shut(), told"),
    ("窗形：低音的也照别的声道", HEAD, "one(id == 3 ? 0 : shape);", "one(shape);"),
    ("类工厂：有人拿着也不算", DLL, "AddRef() override { return (ULONG)InterlockedIncrement(&objects); }\n    ULONG STDMETHODCALLTYPE Release() override { return (ULONG)InterlockedDecrement(&objects); }", "AddRef() override { return 2; }\n    ULONG STDMETHODCALLTYPE Release() override { return 1; }"),
    ("攒着的一串：搬到新地方时丢了剩下的", DLL, "if (size) memcpy(bigger, data, size);", "if (size) memset(bigger, 0, size);"),
    ("攒着的一串：扔的时候多扔一个字节", DLL, "data += bytes, size -= bytes; }", "data += bytes + 1, size -= bytes + 1; }"),
]


def run(*args, **more):
    return subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace", **more)


def fresh(folder):
    shutil.rmtree(folder, ignore_errors=True), os.makedirs(folder)
    return folder


def clone(source, to):
    shutil.rmtree(to, ignore_errors=True)
    subprocess.run(["cp", "-cR", source, to], check=True)


def build(name, change=None):
    """拷一份、弄坏、编好；答 (编好的在哪, 没编过的话说了什么)"""
    tree = fresh(os.path.join(work, "trees", name))
    for folder in ("base/media", "base/d3d12"): shutil.copytree(os.path.join(root, folder), os.path.join(tree, folder))
    if change:
        path, before, after = change
        text = open(os.path.join(tree, path), encoding="utf-8").read()
        if text.count(before) != 1: return None, "锚点对不上（%d 处）" % text.count(before)
        open(os.path.join(tree, path), "w", encoding="utf-8").write(text.replace(before, after))
    built = run(os.path.join(tree, "base/media/build.sh"), os.path.join(tree, "out"), "aac")
    return (None, built.stdout[-600:]) if built.returncode else (os.path.join(tree, "out"), "")


def ask(own, home, bits, to):
    """在底座上跑一遍考题；答比对脚本说的（全对是空的）"""
    seen = {**os.environ, "KEAINIE_BASE_HEADLESS": "1", "KEAINIE_BASE_RT": own, "KEAINIE_HOME": home}
    with open(to + ".raw", "wb") as out, open(to + ".err", "wb") as wrong:
        try: subprocess.run(["nice", base, "--ntdll-start", os.path.join(own, "lib/wine/x86_64-windows/ntdll.dll"), "./aac%s.exe" % bits], cwd=work, env=seen, stdin=subprocess.DEVNULL, stdout=out, stderr=wrong, timeout=300)
        except subprocess.TimeoutExpired: pass
    lines = [line for line in open(to + ".raw", "rb").read().replace(b"\r", b"").splitlines(True) if line.startswith(b"MF/")]
    open(to, "wb").write(b"".join(lines))
    if not lines: return "一行也没答"
    real = os.path.join(here, "answers/aac-windows-11.tsv")
    if bits: # H.264 的解码器还没有 32 位的，那两行 32 位的考题不问
        lines = [line for line in open(real, encoding="utf-8") if not line.startswith("MF/factory_h264")]
        real = to + ".real"
        open(real, "w", encoding="utf-8").write("".join(lines))
    said = run("python3", "-I", os.path.join(here, "compare.py"), real, to, os.path.join(here, "answers/aac-gaps.tsv"))
    return said.stdout if said.returncode else ""


def check(name, change=None):
    """答 (哪几种位数抓到了, 说了什么)；没编过是 None"""
    built, wrong = build(name, change)
    if not built: return None, wrong
    own = runtimes.get()
    home = os.path.join(work, "home-" + name)
    try:
        for one in MADE: os.unlink(os.path.join(own, "lib/wine", one)), shutil.copyfile(os.path.join(built, one), os.path.join(own, "lib/wine", one))
        clone(warm, home)
        said = {bits or "64": ask(own, home, bits, os.path.join(answers, name + (bits or "64") + ".tsv")) for bits in ("", "32")}
    finally:
        shutil.rmtree(home, ignore_errors=True), shutil.rmtree(os.path.join(work, "trees", name), ignore_errors=True), runtimes.put(own)
    return [bits for bits in said if said[bits]], said


places = [one for one in PLACES if only in one[0]]
if not places: sys.exit("没有叫这个的")
os.makedirs(work, exist_ok=True)
answers = fresh(os.path.join(work, "answers"))
for compiler, name in (("x86_64", "aac.exe"), ("i686", "aac32.exe")): # 开关和 ask-aac.sh 里的一样
    more = [] if compiler == "x86_64" else ["-Wl,--large-address-aware"]
    made = run(compiler + "-w64-mingw32-g++", "-std=c++17", "-O2", "-Wno-missing-field-initializers", "-Wa,-W", "-static", *more, "-o", os.path.join(work, name), "aac.cpp", *("-l" + one for one in ("mfplat", "mfuuid", "ole32", "oleaut32", "uuid", "strmiids", "wmcodecdspuuid")), cwd=here)
    if made.returncode: sys.exit(made.stdout)
runtimes, warm = queue.Queue(), fresh(os.path.join(work, "warm"))
clones = [os.path.join(work, "rt-%d" % i) for i in range(AT_ONCE)]
try:
    for one in clones: clone(runtime, one), runtimes.put(one)
    ask(runtime, warm, "", os.path.join(answers, "warm.tsv")) # 头一回开门要备登记项，后面的都拿它的克隆
    caught, said = check("good")
    if caught is None or caught: sys.exit("没弄坏的就没过：%s" % said)
    missed = 0
    with ThreadPoolExecutor(AT_ONCE) as many: done = list(many.map(lambda i: check("%02d" % i, places[i][1:]), range(len(places))))
    for (name, *_), (caught, said) in zip(places, done):
        if caught: # 说一声头一行对不上的是哪行、几行
            whole = said[caught[0]].splitlines()
            print("抓到　%s｜%s 位｜%d 行，头一行 %s" % (name, "、".join(caught), sum(line.startswith("  我们 ") for line in whole), whole[0]))
        else: missed += 1; print("%s%s" % (name.join(("没抓到　", "")) if caught is not None else "没编过　" + name + "\n", "" if caught is not None else said))
    print("抓到 %d 处，没抓到 %d 处" % (len(places) - missed, missed))
finally:
    for one in clones + [warm, os.path.join(work, "trees")]: shutil.rmtree(one, ignore_errors=True)
sys.exit(missed != 0)
