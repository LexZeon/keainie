// SPDX-License-Identifier: MIT
// 不经过 Wine，直接试解码器 Mac 那一半（base/media/unix）：
//   native 比 <答案> <streams 文件夹>   小视频解出来的每一幅，和真 Windows 的摘要一样
//   native 出 <码流>                   解出来的画裁好，按 I420 写到标准输出（conformance.py 用）
//   native 坏 <streams 文件夹> <几回>   码流改坏、截断、拼错，不许崩（配内存检查器跑）；大多只过切单元、读片头那一段，每 64 回真解一遍
//   native 撑 <streams 文件夹>          专门造来卡死、撑爆内存的码流：几百 KB，要在几秒里、几十 MB 里过完
#include <algorithm>
#include <array>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <iterator>
#include <VideoToolbox/VideoToolbox.h>
#include <mach/mach.h>
#include <random>
#include <string>
#include <unistd.h>
#include <vector>
#include "kvid.h"
#include "unix/h264.h"

extern "C" unsigned (*const __wine_unix_call_funcs[])(void *);
static unsigned call(unsigned which, void *args) { return __wine_unix_call_funcs[which](args); }
typedef std::vector<uint8_t> Bytes;

static Bytes read_file(const std::string &path)
{
    std::ifstream f(path, std::ios::binary);
    return Bytes(std::istreambuf_iterator<char>(f), std::istreambuf_iterator<char>());
}

// 看得见的那一块的摘要，和 h264.cpp 的 shown_hash 一样算
static std::string shown_hash(const Bytes &d, const kvid_pull &p)
{
    uint64_t h = 14695981039346656037ull;
    for (size_t y = 0; y < p.shown_high; y++)
        for (size_t x = 0; x < p.shown_wide; x++) h = (h ^ d[y * p.wide + x]) * 1099511628211ull;
    for (size_t y = 0; y < p.shown_high / 2; y++)
        for (size_t x = 0; x < p.shown_wide; x++) h = (h ^ d[(size_t)p.wide * p.high + y * p.wide + x]) * 1099511628211ull;
    char text[32];
    snprintf(text, sizeof text, "%016llx", (unsigned long long)h);
    return text;
}

static void write_shown(const Bytes &d, const kvid_pull &p)
{
    const auto plane = [&](size_t from, size_t part) {
        for (size_t y = 0; y < p.shown_high / part; y++) fwrite(&d[from + (y + p.top / part) * (p.wide / part) + p.left / part], 1, p.shown_wide / part, stdout);
    };
    const size_t luma = (size_t)p.wide * p.high;
    plane(0, 1), plane(luma, 2), plane(luma * 5 / 4, 2);
}

// 一次给 step 个字节，全解出来，答每一幅的摘要；write：不要摘要，写到标准输出
static std::vector<std::string> decode(const Bytes &all, size_t step, bool write = false)
{
    std::vector<std::string> out;
    kvid_open open = {};
    call(KVID_OPEN, &open);
    const auto pull = [&] {
        for (;;) {
            kvid_pull p = {};
            p.stream = open.stream, call(KVID_PULL, &p);
            if (!p.picture) return;
            Bytes d((size_t)p.wide * p.high * 3 / 2);
            kvid_copy copy = { p.picture, (uint64_t)(uintptr_t)d.data(), d.size(), (uint32_t)(write ? KVID_I420 : KVID_NV12), p.wide, 0 };
            call(KVID_COPY, &copy);
            if (write) write_shown(d, p);
            else out.push_back(copy.bytes == d.size() ? shown_hash(d, p) : "没拷出来");
            kvid_handle drop = { open.stream, p.picture };
            call(KVID_DROP, &drop);
        }
    };
    for (size_t at = 0; at < all.size(); at += step) {
        kvid_push push = { open.stream, (uint64_t)(uintptr_t)&all[at], (uint32_t)std::min(step, all.size() - at), 1, KVID_NONE, KVID_NONE };
        call(KVID_PUSH, &push), pull();
    }
    kvid_handle h = { open.stream, 0 };
    call(KVID_DRAIN, &h), pull(), call(KVID_CLOSE, &h);
    return out;
}

static int compare(const char *answers, const std::string &folder)
{
    static const char *const names[] = { "plain", "order", "crop", "full", "gray", "lace", "keys", "deep", "switch", "sets", "pps", "forget", "slices", "open", "refresh", "prefix", "spare", "groups", "square", "aspects", "ranges", "fields", "matrix_smpte170m", "matrix_bt470bg", "matrix_smpte240m", "matrix_bt2020nc", "matrix_fcc" };
    std::ifstream f(answers);
    std::vector<std::string> lines;
    for (std::string line; std::getline(f, line);) lines.push_back(line);
    int bad = 0;
    size_t done = 0;
    for (const char *name : names) {
        if (!strcmp(name, "gray") && !VTIsHardwareDecodeSupported(kCMVideoCodecType_H264)) {
            printf("gray 没比：这台没有硬件解码器，系统的软件解码器解不全黑白的\n");
            continue;
        }
        done++;
        const std::string key = "MF/" + std::string(name) + "_order\t";
        const auto row = std::find_if(lines.begin(), lines.end(), [&](const std::string &line) { return !line.compare(0, key.size(), key); });
        // 「几幅 时间+长度 字节数 摘要 | 时间+长度 字节数 摘要 …」
        std::vector<std::string> want;
        if (row != lines.end())
            for (size_t at = row->find("+"); at != std::string::npos; at = row->find("+", at + 1)) {
                const size_t bytes = row->find(' ', at), hash = row->find(' ', bytes + 1);
                if (hash != std::string::npos) want.push_back(row->substr(hash + 1, 16));
            }
        if (!want.empty()) want.pop_back(); // 最后一幅是题里排干以后又给了一回的头一幅，这里不重给
        const Bytes stream = read_file(folder + "/" + name + ".h264");
        for (const size_t step : { (size_t)65536, (size_t)97 }) {
            const std::vector<std::string> got = decode(stream, step);
            if (!want.empty() && got == want) continue;
            const size_t same = (size_t)(std::mismatch(got.begin(), got.begin() + (ptrdiff_t)std::min(got.size(), want.size()), want.begin()).first - got.begin());
            printf("%s（一次给 %zu 个字节）：我们 %zu 幅，真 Windows %zu 幅，头 %zu 幅一样\n", name, step, got.size(), want.size(), same), bad++;
        }
    }
    if (!bad) printf("%zu 条小视频，和真 Windows 一样\n", done);
    return bad != 0;
}

static int broken(const std::string &folder, int times)
{
    std::vector<Bytes> streams;
    for (const char *name : { "plain", "order", "crop", "full", "gray", "lace", "keys", "deep", "switch", "slices", "open" }) streams.push_back(read_file(folder + "/" + name + ".h264"));
    std::mt19937 random(1);
    size_t pictures = 0, solved = 0;
    for (int i = 0; i < times; i++) {
        Bytes one = streams[random() % streams.size()];
        // 改在前面的多：参数集和片头都在单元的头几十个字节里
        std::vector<size_t> units;
        for (size_t at = 0; at + 3 < one.size(); at++)
            if (!one[at] && !one[at + 1] && one[at + 2] == 1) units.push_back(at + 3);
        for (int k = 1 + (int)(random() % 6); k > 0 && !units.empty(); k--) {
            const size_t at = units[random() % (random() % 2 ? std::min<size_t>(units.size(), 4) : units.size())] + random() % 24;
            if (at < one.size()) one[at] = random() % 3 ? (uint8_t)random() : (uint8_t)(one[at] ^ (1u << (random() % 8)));
        }
        if (random() % 4 == 0) one.resize(random() % (one.size() + 1));
        if (random() % 8 == 0) {
            const Bytes &other = streams[random() % streams.size()];
            one.insert(one.begin() + (ptrdiff_t)(random() % (one.size() + 1)), other.begin(), other.begin() + (ptrdiff_t)(random() % other.size()));
        }
        h264::Splitter splitter;
        const size_t step = random() % 2 ? 65536 : 1 + random() % 300;
        for (size_t at = 0; at < one.size(); at += step) {
            Bytes piece(one.begin() + (ptrdiff_t)at, one.begin() + (ptrdiff_t)std::min(one.size(), at + step)); // 单独一块，读过头就抓得到
            splitter.push(piece.data(), piece.size(), random() % 2 ? (int64_t)at - 100 : KVID_NONE, KVID_NONE, random() % 4 != 0);
        }
        splitter.drain(), pictures += splitter.ready.size();
        if (i % 64 == 0) solved += decode(one, step).size();
    }
    printf("改坏 %d 份，切出 %zu 幅，真解了 %zu 幅，没崩\n", times, pictures, solved);
    return 0;
}

static size_t footprint()
{
    task_vm_info_data_t info = {};
    mach_msg_type_number_t size = TASK_VM_INFO_COUNT;
    return task_info(mach_task_self(), TASK_VM_INFO, (task_info_t)&info, &size) ? 0 : (size_t)info.phys_footprint;
}
static int hostile(const std::string &folder)
{
    // 一条小视频里第 which 个 want 号单元
    const auto kind_of = [&](const char *name, int want, int which) {
        const Bytes all = read_file(folder + "/" + name + ".h264");
        for (size_t at = 0, from = 0; at + 3 <= all.size(); at++)
            if (!all[at] && !all[at + 1] && (at + 3 == all.size() || all[at + 2] == 1)) {
                if (from && (all[from] & 31) == want && !which--) return Bytes(all.begin() + (ptrdiff_t)from, all.begin() + (ptrdiff_t)at);
                from = at + 3;
            }
        abort();
    };
    const auto kind = [&](int want, int which) { return kind_of("plain", want, which); };
    const auto add = [](Bytes &to, Bytes one, size_t length = SIZE_MAX) {
        one.resize(std::min(length, one.size()));
        const uint8_t start[] = { 0, 0, 1 };
        to.insert(to.end(), start, start + 3), to.insert(to.end(), one.begin(), one.end());
    };
    const Bytes sps = kind(7, 0), pps = kind(8, 0), first = kind(5, 0), one = kind(1, 0), two = kind(1, 1);
    Bytes long_pps = pps, long_sps = sps;
    long_pps.resize(60000, 0xff), long_sps.resize(60000, 0xff);
    struct Try { const char *name; Bytes data; size_t step; };
    std::vector<Try> tries;
    // 说有 2 的 31 次方组片：数位数的那个圈转不完
    tries.push_back({ "几组片", { 0, 0, 1, 0x68, 0xc0, 0, 0, 3, 0, 0x10, 0, 0, 3, 0, 0x27, 0xff, 0xff, 0xc0, 0, 0, 1 }, 4096 });
    // 参数集很长，后面跟着很多小片：一片抄一份就是几个 GB
    for (const bool same : { true, false }) {
        Bytes all;
        add(all, long_sps), add(all, long_pps), add(all, first, 12);
        for (int i = 0; i < 20000; i++) add(all, same || i % 2 ? one : two, 12);
        tries.push_back({ same ? "同一幅很多片" : "很多幅", all, SIZE_MAX });
    }
    // 一个单元很长，切碎了给：每次从头找就按平方涨
    Bytes ones(4 << 20, 1);
    ones[0] = ones[1] = 0;
    tries.push_back({ "很长的单元", ones, 188 });
    int bad = 0;
    for (const Try &t : tries) {
        alarm(60);
        const size_t before = footprint();
        const clock_t from = clock();
        h264::Splitter splitter;
        for (size_t at = 0; at < t.data.size(); at += std::min(t.step, t.data.size() - at)) splitter.push(&t.data[at], std::min(t.step, t.data.size() - at), KVID_NONE, KVID_NONE, true);
        splitter.drain();
        const double took = (double)(clock() - from) / CLOCKS_PER_SEC;
        const size_t after = footprint(), more = after > before ? (after - before) >> 20 : 0;
        if (took > 3 || more > 100) printf("%s：%zu 字节花了 %.1f 秒、%zu MB\n", t.name, t.data.size(), took, more), bad++;
    }
    // 片头一直不变，这一幅永远不完：一边给一边看，内存不许跟着涨
    {
        Bytes all;
        add(all, sps), add(all, pps);
        h264::Splitter splitter;
        splitter.push(all.data(), all.size(), KVID_NONE, KVID_NONE, true), all.clear();
        while (all.size() < 1 << 20) add(all, first, 12);
        const size_t before = footprint();
        for (int i = 0; i < 32; i++) splitter.push(all.data(), all.size(), i, KVID_NONE, true);
        const size_t after = footprint(), more = after > before ? (after - before) >> 20 : 0;
        if (more > 100) printf("永远不完的一幅：给了 32 MB，多占 %zu MB\n", more), bad++;
    }
    // 每一幅都换参数集、都解不出来：开一个会话要几毫秒，一份样本不许把程序停在里头
    {
        Bytes all;
        const Bytes other_sps = kind_of("order", 7, 0), other_pps = kind_of("order", 8, 0), other = kind_of("order", 5, 0);
        while (all.size() < 300000) add(all, sps), add(all, pps), add(all, first, 12), add(all, other_sps), add(all, other_pps), add(all, other, 12);
        alarm(200);
        const auto from = std::chrono::steady_clock::now();
        const size_t shown = decode(all, SIZE_MAX).size();
        const double took = std::chrono::duration<double>(std::chrono::steady_clock::now() - from).count();
        if (took > 5) printf("每一幅都换参数集：%zu 字节花了 %.1f 秒，出了 %zu 幅\n", all.size(), took, shown), bad++;
        alarm(60);
        // 后面来了好的，照样放得出来
        const Bytes good = read_file(folder + "/plain.h264");
        const size_t want = decode(good, SIZE_MAX).size();
        kvid_open open = {};
        call(KVID_OPEN, &open);
        size_t got = 0;
        for (const Bytes *part : { (const Bytes *)&all, &good }) {
            kvid_push push = { open.stream, (uint64_t)(uintptr_t)part->data(), (uint32_t)part->size(), 1, KVID_NONE, KVID_NONE };
            kvid_handle h = { open.stream, 0 };
            call(KVID_PUSH, &push), call(KVID_DRAIN, &h), got = 0;
            for (;; got++) {
                kvid_pull p = {};
                p.stream = open.stream, call(KVID_PULL, &p);
                if (!p.picture) break;
                kvid_handle drop = { open.stream, p.picture };
                call(KVID_DROP, &drop);
            }
        }
        kvid_handle h = { open.stream, 0 };
        call(KVID_CLOSE, &h);
        if (got != want) printf("坏的后面接着放好的：出了 %zu 幅，该有 %zu 幅\n", got, want), bad++;
    }
    // 位数写得很大的 SPS 不许收：收了就把好的那个顶掉
    for (const auto &numbers : { std::array<uint32_t, 3>{ 0x7fffffff, 0, 0 }, { 0xfffffffe, 0, 0 }, { 0, 0xfffffffe, 0 }, { 0, 0, 0xfffffffe }, { 13, 0, 0 }, { 0, 0, 13 } }) {
        h264::Writer w;
        const auto ue = [&](uint32_t v) {
            const uint64_t k = (uint64_t)v + 1;
            int bits = 0;
            while (k >> bits) bits++;
            for (int i = 1; i < bits; i++) w.bit(0);
            for (int i = bits; i--;) w.bit((uint32_t)(k >> i) & 1);
        };
        for (const uint32_t byte : { 0x67u, 66u, 0u, 30u })
            for (int i = 8; i--;) w.bit(byte >> i & 1);
        ue(0), ue(numbers[0]), ue(numbers[1]), ue(numbers[2]), ue(1), w.bit(0), ue(4), ue(3), w.bit(1), w.bit(1), w.bit(0), w.bit(0), w.end();
        if (h264::read_sps(w.out.data(), w.out.size()).good) printf("SPS 里写着 %u、%u、%u 的也收了\n", numbers[0], numbers[1], numbers[2]), bad++;
    }
    if (!bad) printf("造来卡死、撑爆内存的都过了\n");
    return bad != 0;
}

int main(int count, char **args)
{
    if (count == 4 && !strcmp(args[1], "比")) return compare(args[2], args[3]);
    if (count == 3 && !strcmp(args[1], "出")) return decode(read_file(args[2]), 65536, true), 0;
    if (count == 3 && !strcmp(args[1], "撑")) return hostile(args[2]);
    if (count == 4 && !strcmp(args[1], "坏")) return broken(args[2], atoi(args[3]));
    return 2;
}
