#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
# 故意弄坏解码器，看检查抓不抓得到：break.py <环境> [名字里有的字]。在拷出来的一份里弄，一次一处，每处约 10 秒。
# 先跑一遍没弄坏的；Mac 那一半的走 native.sh 那套比法，Windows 那一半的走 ours.sh。
import os, shutil, subprocess, sys

here = os.path.dirname(os.path.abspath(__file__))
root = os.path.abspath(os.path.join(here, "..", ".."))
work = os.path.join(root, "target", "media-probe", "break")
env = sys.argv[1]
only = sys.argv[2] if len(sys.argv) > 2 else ""
HEAD, DECODE, DLL = "base/media/unix/h264.h", "base/media/unix/decode.mm", "base/media/pe/msmpeg2vdec.cpp"
# 名字、文件、原来的、弄坏成的；最后写 DLL 的，要整个走一遍才看得出来（半路开始放、时间，native.sh 不比）
# 不列的：一条条刷新的恢复点也当起点——系统解不了，出来的一样，只是白解一段
PLACES = [
    ("次序：扔掉参考的那幅还用原来的", HEAD, "const int32_t mine = h.forget ? 0 : ", "const int32_t mine = "),
    ("次序：高位不往上走", HEAD, "now += most;", "now += 0;"),
    ("次序：攒的幅数少一", DECODE, "same > (size_t)waiting[first]->from.sps->reorder", "same + 1 > (size_t)waiting[first]->from.sps->reorder"),
    ("组：扔掉参考的不另起一组", DECODE, "if (p->idr || p->forget) group++;", "if (p->idr) group++;"),
    ("参数集：换了的 PPS 不给系统", DECODE, "add(out, *one.pps), given[one.id] = one.pps;", "given[one.id] = one.pps;"),
    ("参数集：换了 SPS 不重开", DECODE, "if (!session || !same(now_sps, p.sps->bare)) {", "if (!session) {"),
    ("黑白：当有限范围的要", DECODE, "!status && !p.sps->chroma && ", "false && "),
    ("切单元：切碎了给的不接", HEAD, "cut(!pieces);", "cut(true);"),
    ("切单元：前缀单元当新的一幅", HEAD, " && kind != 14", ""),
    ("恢复点：前面放的 B 也交给系统", DECODE, "if (group == open_group && p->order < open_order) return;", "", DLL),
    ("参数集：几组片不查", HEAD, "if (p.groups - 1 > 7) return p;", ""),
    ("参数集：位数不查", HEAD, "if (frame_num_more > 12 || type > 2 || order_more > 12) return s;", ""),
    ("切单元：每次从头找", HEAD, "std::max(from, seen)", "from"),
    ("时间：参数集单独给的不认后面那份的", HEAD, "said.time == NONE && i < marks.size()", "false && i < marks.size()", DLL),
    ("时间：负的当没说", DLL, "const bool timed = held.time != KVID_NONE;", "const bool timed = held.time > 0;"),
    ("长度：不看下一幅", DLL, "gap = (LONGLONG)apart;", "gap = 0;"),
    ("类型：换了输入，输出还留着", DLL, "drop(output), look = now,", "look = now,"),
    ("类型：给空的不清输出", DLL, "if (!(flags & MFT_SET_TYPE_TEST_ONLY)) drop(output);", ""),
    ("没给样本：扔掉一幅", DLL, "if (!into->pSample) return E_INVALIDARG;", "if (!into->pSample) return forget(), E_INVALIDARG;"),
    ("没挑输出就不收", DLL, "if (output && ready()) return MF_E_NOTACCEPTING;", "if (!output) return MF_E_TRANSFORM_TYPE_NOT_SET;"),
    ("排干：最后一幅不出", HEAD, "void drain() { cut(true), end_picture(true), ", "void drain() { cut(true), "),
    ("裁剪：看得见的大小照没裁的报", DLL, "now.shown_wide = held.shown_wide", "now.shown_wide = held.wide"),
    ("换格式：全范围变了不说", DLL, "now.full = held.full_range;", "now.full = look.full;"),
    ("矩阵：BT.601 当 BT.709", DLL, "case 5: case 6: return MFVideoTransferMatrix_BT601;", "case 5: case 6: return MFVideoTransferMatrix_BT709;"),
    ("设备：答收下了", DLL, "return param ? E_NOINTERFACE : S_OK;", "return S_OK;"),
    ("时间：没给的从头不加", DLL, "next = (LONGLONG)((ULONGLONG)time + (ULONGLONG)lasts);", "next = time;"),
    ("长度：帧率不四舍五入", DLL, "10000000ull * down + up / 2", "10000000ull * down"),
    ("输出类型：少报一样", DLL, "index >= std::size(outputs)", "index + 1 >= std::size(outputs)"),
    ("输出大小：报 1.5 倍", DLL, "look.wide * look.high * 2 : 1920", "look.wide * look.high * 3 / 2 : 1920"),
    ("奇数宽高不凑偶数", DLL, "(x + 1) & ~1u", "x"),
    ("冲掉：攒着的还留着", DLL, "case MFT_MESSAGE_COMMAND_FLUSH: reset(); break;", "case MFT_MESSAGE_COMMAND_FLUSH: break;"),
    ("封顶：一幅收多少片都行", HEAD, "if (now->parts.size() >= ", "if ((size_t)-1 == "),
    ("封顶：一直开会话", DECODE, "if (wasted > MOST_WASTED && ", "if (wasted > MOST_WASTED * 100000 && "),
    ("时间：没说的不记", HEAD, "marks.push_back({ took", "if (time != NONE || marks.empty()) marks.push_back({ took", DLL),
    ("时间：借来的算用掉", HEAD, "said = marks[i];", "said = marks[i], marks[i].time = NONE;", DLL),
    ("时间：用过的还能用", HEAD, "marks.front().time = marks.front().lasts = NONE;", "", DLL),
    ("时间：说过的也接着数", DLL, "if (counting) next = ", "next = "),
    ("长度：两场的不加起来", HEAD, "now->lasts += said.lasts;", "(void)0;", DLL),
    ("长度：要快的也看后一幅", DECODE, " && !s->hurry", "", DLL),
    ("长度：不看上一幅", DLL, "held.time : shown,", "held.time : KVID_NONE,"),
    ("长度：排干以后还和前一段比", DLL, "drained = false, gap = 0, shown = KVID_NONE,", "drained = false,"),
    ("时间：排干以后接着数", DLL, ", counting = false, next = 0; // 排干", "; // 排干"),
    ("只有一场：后面接着用那个会话", DECODE, "(!p->whole || single)", "!p->whole", DLL),
    ("长度：只有一场的照说的", HEAD, "if (!now->whole) now->lasts = NONE;", "", DLL),
    ("宽高比：没说的当一比一", DLL, "said ? held.aspect_x : look.aspect_x", "said ? held.aspect_x : 1"),
    ("矩阵：没说的当没有", DLL, "case 2: return before;", ""),
    ("排干以后：次序接着算", HEAD, "end_picture(true), order = Order(), recovery = false, began_set = false; }", "end_picture(true); }", DLL),
    ("排干以后：接着用上一段的参考", DECODE, "if (s->drained) s->started = false, s->group++;", "", DLL),
    ("排干以后：会话不重开", DECODE, "(!started && !p->idr) || ", "", DLL),
    ("只有一场：系统猜的不换", DECODE, "return one.from.whole ? y : ", "return true ? y : ", DLL),
    ("只有一场：关键帧不重开", DECODE, " || (p->idr && (!p->whole || single))) close();", ") close();", DLL),
    ("要快的也晚一幅", DLL, "const bool whole = sub", "const bool whole = false && sub"),
]


def run(*args, **more):
    return subprocess.run(args, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace", **more)


def copy():
    shutil.rmtree(work, ignore_errors=True)
    for folder in ("base/media", "base/d3d12", "tools/media-probe"): shutil.copytree(os.path.join(root, folder), os.path.join(work, folder))


def check(half):
    """答 (过没过, 说了什么)；没编过、没跑起来是 None：真有对不上的行才算抓到"""
    if half != DLL: said = run(os.path.join(work, "tools/media-probe/native.sh"), "64")
    else:
        libs = os.path.join(root, "target", "media-probe", "break-libs")
        built = run(os.path.join(work, "base/media/build.sh"), libs)
        if built.returncode: return None, built.stdout[-400:]
        said = run(os.path.join(work, "tools/media-probe/ours.sh"), env, libs, env={**os.environ, "KEAINIE": os.environ.get("KEAINIE", os.path.join(root, "target/release/keainie"))})
    if said.returncode and "真 Windows" not in said.stdout: return None, said.stdout[-400:]
    return said.returncode == 0, said.stdout[-400:]


copy()
places = [one for one in PLACES if only in one[0]]
if not places: sys.exit("没有叫这个的")
halves = {one[4] if one[4:] else one[1] if one[1] == DLL else HEAD for one in places}
if DLL in halves and not os.path.exists(os.path.join(root, "target/media-probe/break-libs/x86_64-unix/d3d12.so")): # 启动器要那几个文件齐了才肯用
    run(os.path.join(root, "base/d3d12/build.sh"), os.path.join(root, "target/media-probe/break-libs"))
for half in halves:
    good, said = check(half)
    if not good: sys.exit("没弄坏的就没过：\n" + said)
caught = missed = 0
for name, path, before, after, *half in places:
    whole = os.path.join(work, path)
    text = open(whole, encoding="utf-8").read()
    if text.count(before) != 1: print("锚点对不上（%d 处）：%s" % (text.count(before), name)); missed += 1; continue
    open(whole, "w", encoding="utf-8").write(text.replace(before, after))
    good, said = check(half[0] if half else path)
    open(whole, "w", encoding="utf-8").write(text)
    if good is False: caught += 1
    else: missed += 1; print("%s：%s" % ("没抓到" if good else "没编过", name)); print("" if good else said)
print("抓到 %d 处，没抓到 %d 处" % (caught, missed))
sys.exit(missed != 0)
