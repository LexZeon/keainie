// SPDX-License-Identifier: MIT
// 坏的着色器喂给翻译器：不许崩、不许读过界、不许转不出来、不许把内存吃光，只许答「读坏了」或者「不会」。
// 着色器是程序给的，文件坏了、故意造的都可能，一个坏的不该带走整个程序。
// 头一半是手造的 DXIL 位码（编码见公开的 LLVM BitCodeFormat 说明），每样单独一个进程、限 6 GB 内存和 20 秒；
// 后一半把给的着色器文件随便改几个字、截短，一份改很多回。用地址、未定义行为检查器编（bad.sh）。
// 用法：bad <每份改几回> [着色器文件…]；一样都没出事退出 0
#include "dxil.h"
#include <chrono>
#include <csignal>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <functional>
#include <iterator>
#include <pthread.h>
#include <random>
#include <string>
#include <sys/resource.h>
#include <sys/wait.h>
#include <unistd.h>
#include <vector>

typedef std::vector<uint8_t> Bytes;
typedef std::vector<uint64_t> List;

// 写位码：定长、变长、块、不带缩写的记录
struct Bits {
    std::vector<bool> bits;
    std::vector<std::pair<size_t, unsigned>> open; // 块的长度写在哪、外面那层的缩写号几位
    unsigned width = 2;

    void fixed(uint64_t v, unsigned n)
    {
        for (unsigned i = 0; i < n; i++) bits.push_back(i < 64 && (v >> i & 1));
    }
    void variable(uint64_t v, unsigned n)
    {
        const uint64_t top = 1ull << (n - 1);
        for (; v >= top; v >>= n - 1) fixed((v & (top - 1)) | top, n);
        fixed(v, n);
    }
    void align()
    {
        while (bits.size() % 32) bits.push_back(false);
    }
    void enter(unsigned id, unsigned inside = 4)
    {
        fixed(1, width), variable(id, 8), variable(inside, 4), align();
        open.push_back({ bits.size(), width });
        fixed(0, 32);
        width = inside;
    }
    void leave()
    {
        fixed(0, width), align();
        const auto [at, outside] = open.back();
        open.pop_back();
        const size_t words = (bits.size() - at) / 32 - 1;
        for (unsigned i = 0; i < 32; i++) bits[at + i] = words >> i & 1;
        width = outside;
    }
    void record(unsigned code, const List &numbers)
    {
        fixed(3, width), variable(code, 6), variable(numbers.size(), 6);
        for (uint64_t v : numbers) variable(v, 6);
    }
    Bytes file() // 装进 DXBC 容器：计算着色器 6.0
    {
        while (!open.empty()) leave();
        Bytes code = { 'B', 'C', 0xC0, 0xDE };
        for (size_t i = 0; i < bits.size(); i += 8) {
            uint8_t v = 0;
            for (size_t k = 0; k < 8; k++) v |= (uint8_t)bits[i + k] << k;
            code.push_back(v);
        }
        const uint32_t size = (uint32_t)code.size(), head[] = { 0, 0, 0, 0, 0, 1, 68 + size, 1, 36, 0, 24 + size, 5u << 16 | 0x60, (24 + size) / 4, 0, 0x100, 16, size };
        Bytes whole((const uint8_t *)head, (const uint8_t *)(head + 17));
        memcpy(&whole[0], "DXBC", 4), memcpy(&whole[36], "DXIL", 4), memcpy(&whole[52], "DXIL", 4);
        whole.insert(whole.end(), code.begin(), code.end());
        return whole;
    }
};
uint64_t sign(int64_t v) { return v < 0 ? (uint64_t)-v << 1 | 1 : (uint64_t)v << 1; }
List letters(const char *text, List before = {})
{
    for (; *text; text++) before.push_back((uint8_t)*text);
    return before;
}

// 一个最小的模块，哪一段要坏就换哪一段。类型：0 void、1 i32、2 float、3 void()、4 i32(i32)、5 元数据，6 起是 types 里的；
// 值：0 是 main，1 是 dx.op.f.i32，2 起是 globals、constants 里的
struct Module {
    std::vector<std::pair<unsigned, List>> types;
    std::function<void(Bits &)> globals, constants, body, metadata;

    Bytes build() const
    {
        Bits o;
        o.enter(8), o.record(1, { 1 });
        o.enter(17), o.record(2, {}), o.record(7, { 32 }), o.record(3, {}), o.record(21, { 0, 0 }), o.record(21, { 0, 1, 1 }), o.record(16, {});
        for (const auto &[code, numbers] : types) o.record(code, numbers);
        o.leave();
        if (globals) globals(o);
        o.record(8, { 3, 0, 0 }), o.record(8, { 4, 0, 1 });
        if (constants) o.enter(11), constants(o), o.leave();
        o.enter(15), o.record(1, letters("m")), o.record(3, { 0, 1, 0 }); // 0：名字，1：空着的一项
        if (metadata) metadata(o);
        else o.record(4, letters("dx.entryPoints")), o.record(10, { 1 });
        o.leave();
        o.enter(14), o.record(1, letters("dx.op.f.i32", { 1 })), o.leave();
        o.enter(12);
        if (body) body(o);
        else o.record(1, { 1 }), o.record(10, {});
        o.leave();
        return o.file();
    }
};

struct Case {
    std::string name;
    std::function<Bytes()> make;
};
std::vector<Case> cases()
{
    std::vector<Case> all = { { "好的", [] { return Module().build(); } } };
    const auto module = [&](const std::string &name, Module m) { all.push_back({ name, [m] { return m.build(); } }); };
    for (int deep : { 1000, 20000 })
        all.push_back({ "块套块 " + std::to_string(deep) + " 层", [deep] {
                           Bits o;
                           for (int i = 0; i < deep; i++) o.enter(8, 2);
                           return o.file();
                       } });
    // 缩写：[字面量 1，数组，元素]，数组的个数写 2^40
    const auto abbreviation = [&](const std::string &name, std::function<void(Bits &)> element, bool array) {
        all.push_back({ name, [=] {
                           Bits o;
                           o.enter(8, 3), o.fixed(2, 3), o.variable(array ? 3 : 1, 5);
                           if (array) o.fixed(1, 1), o.variable(1, 8), o.fixed(0, 1), o.fixed(3, 3);
                           element(o), o.fixed(4, 3);
                           if (array) o.variable(1ull << 40, 6);
                           for (int i = 0; i < 64; i++) o.fixed(~0u, 32);
                           return o.file();
                       } });
    };
    const auto coded = [](unsigned how, unsigned width) { return [=](Bits &o) { o.fixed(0, 1), o.fixed(how, 3), o.variable(width, 5); }; };
    abbreviation("数组的元素是字面量、2^40 个", [](Bits &o) { o.fixed(1, 1), o.variable(7, 8); }, true);
    abbreviation("数组的元素定长 0 位、2^40 个", coded(1, 0), true);
    abbreviation("变长 0 位", coded(2, 0), false);
    abbreviation("变长 1 位", coded(2, 1), false);
    abbreviation("定长 100 位", coded(1, 100), false);

    all.push_back({ "一条缩写里写死几千个数、用上几万回", [] { // 64 KB 展开成二十亿个
                       Bits o;
                       o.enter(8), o.record(1, { 1 }), o.enter(17);
                       const size_t total = 64 * 8192, n = total / 2 / 9;
                       o.fixed(2, 4), o.variable(n + 1, 5), o.fixed(1, 1), o.variable(21, 8);
                       for (size_t i = 0; i < n; i++) o.fixed(1, 1), o.variable(1, 8);
                       while (o.bits.size() < total) o.fixed(4, 4);
                       return o.file();
                   } });
    const auto one = [](unsigned type, unsigned code, List numbers) { return [=](Bits &o) { o.record(1, { type }), o.record(code, numbers); }; };
    module("向量的元素是自己", { { { 12, { 4, 6 } } }, {}, one(6, 3, {}), [](Bits &o) { o.record(1, { 1 }), o.record(2, { 1, 1, 0 }), o.record(10, {}); }, {} });
    module("数组一层套一层，3 万层，倒着排", [] {
        Module m;
        for (unsigned i = 0; i < 30000; i++) m.types.push_back({ 11, { 1, 7 + i } });
        m.types.push_back({ 1, {} });
        return m;
    }());
    module("数组一层套一层，1 万层，顺着排", [] { // 写这个类型的常量、名字都要一层层往下走
        Module m;
        for (unsigned i = 0; i < 10000; i++) m.types.push_back({ 11, { 1, i ? 5 + i : 1 } });
        m.constants = [](Bits &o) { o.record(1, { 6 + 9999 }), o.record(2, {}); };
        m.globals = [](Bits &o) { o.record(7, { 6 + 9999, 1, 3, 0, 0, 0 }); };
        return m;
    }());
    for (unsigned loops : { 1u, 8u, 31u }) // 循环套循环，每层里再套 62 层 if：该翻得成，栈也不许用光
        all.push_back({ "翻得成：循环 " + std::to_string(loops) + " 层、每层 62 个 if", [loops] {
                           Module m;
                           m.types = { { 7, { 1 } } };
                           m.constants = [](Bits &o) { o.record(1, { 6 }), o.record(4, { sign(1) }); };
                           m.body = [loops](Bits &o) {
                               const unsigned ifs = 62, each = ifs + 2, count = 1 + loops * each + 1;
                               o.record(1, { count }), o.record(11, { 1 }); // 头一块；第 k 层：循环头、一串 if、回去的那块
                               for (unsigned k = 0; k < loops; k++) {
                                   const unsigned at = 1 + k * each, back = at + ifs + 1;
                                   o.record(11, { at + 1 });
                                   for (unsigned i = 1; i <= ifs; i++) o.record(11, { i < ifs ? at + i + 1 : k + 1 < loops ? at + each : back, back, 1 });
                                   o.record(11, { at, k ? back - each : count - 1, 1 }); // 再转一圈，或者出到外面那层的末尾
                               }
                               o.record(10, {});
                           };
                           return m.build();
                       } });
    module("EXTRACTVAL 的下标过界", { { { 18, { 0, 1, 1 } } }, {}, one(6, 3, {}), [](Bits &o) { o.record(1, { 1 }), o.record(26, { 1, 9 }), o.record(10, {}); }, {} });
    const auto load = [](Bits &o) { o.record(1, { 1 }), o.record(20, { 1, 1, 0, 0 }), o.record(10, {}); };
    module("指针换类型换成自己", { { { 8, { 1, 0 } } }, {}, one(6, 11, { 11, 6, 2 }), load, {} });
    module("两个指针换来换去", { { { 8, { 1, 0 } } }, {}, [](Bits &o) { o.record(1, { 6 }), o.record(11, { 11, 6, 3 }), o.record(11, { 11, 6, 2 }); }, load, {} });
    module("GEP 常量指着自己", { { { 8, { 1, 0 } } }, {}, one(6, 20, { 6, 2, 1, 2 }), load, {} });
    module("常量表套着自己", { { { 11, { 2, 6 } }, { 8, { 6, 0 } } }, [](Bits &o) { o.record(7, { 6, 3, 4 }); }, one(6, 7, { 3, 3 }), load, {} });
    module("加法用到自己", { {}, {}, {}, [](Bits &o) { o.record(1, { 1 }), o.record(2, { 0, 1, 0, 0 }), o.record(10, {}); }, {} });
    module("两条换类型的互相用", { {}, {}, {}, [](Bits &o) { o.record(1, { 1 }), o.record(3, { 0xffffffff, 1, 2, 11 }), o.record(3, { 1, 1, 11 }), o.record(10, {}); }, {} });
    module("BR 没有操作数", { {}, {}, {}, [](Bits &o) { o.record(1, { 2 }), o.record(11, {}), o.record(10, {}); }, {} });
    module("BR 去两块、没有条件", { {}, {}, {}, [](Bits &o) { o.record(1, { 2 }), o.record(11, { 1, 1 }), o.record(10, {}); }, {} });
    module("BR 去第 9 块", { {}, {}, {}, [](Bits &o) { o.record(1, { 2 }), o.record(11, { 9 }), o.record(10, {}); }, {} });
    module("SWITCH 少一半", { {}, {}, one(1, 4, { 2 }), [](Bits &o) { o.record(1, { 2 }), o.record(12, { 1, 1, 1, 2 }), o.record(10, {}); }, {} });
    module("声明两块、一条指令也没有", { {}, {}, {}, [](Bits &o) { o.record(1, { 2 }); }, {} });
    module("块没有结尾", { {}, {}, {}, [](Bits &o) { o.record(1, { 1 }), o.record(2, { 1, 1, 0 }); }, {} });
    module("签名一项占 40 亿行", { {}, {}, [](Bits &o) { o.record(1, { 1 }), o.record(4, { sign(9) }), o.record(4, { sign(0xffffffffll) }), o.record(4, { sign(0) }); }, {}, [](Bits &o) {
                                       o.record(2, { 1, 2 }), o.record(2, { 1, 3 }), o.record(2, { 1, 4 });                               // 2：9；3：-1；4：0
                                       o.record(3, { 5, 1, 3, 5, 0, 5, 4, 3, 5, 5 }), o.record(3, { 6 }), o.record(3, { 7, 7, 0 }); // 5：那一项；6：只有它的表；7：输入、输出
                                       o.record(3, { 0, 1, 8 }), o.record(4, letters("dx.entryPoints")), o.record(10, { 8 });
                                   } });
    module("剪裁距离一列也没有", { {}, {}, [](Bits &o) { o.record(1, { 1 }), o.record(4, { sign(9) }), o.record(4, { sign(1) }), o.record(4, { sign(0) }), o.record(4, { sign(6) }); }, {}, [](Bits &o) {
                                     o.record(2, { 1, 2 }), o.record(2, { 1, 3 }), o.record(2, { 1, 4 }), o.record(2, { 1, 5 }); // 2：9；3：1；4：0；5：6
                                     o.record(3, { 5, 1, 3, 6, 0, 5, 4, 5, 5, 5 }), o.record(3, { 7 }), o.record(3, { 8, 8, 0 });
                                     o.record(3, { 0, 1, 9 }), o.record(4, letters("dx.entryPoints")), o.record(10, { 9 });
                                 } });
    for (unsigned op = 0; op < 160; op++)
        module("dx.op " + std::to_string(op) + " 一个参数都不给", { {}, {}, one(1, 4, { sign(op) }), [](Bits &o) { o.record(1, { 1 }), o.record(34, { 0, 1u << 15, 4, 2, 1 }), o.record(10, {}); }, {} });
    return all;
}

// 库里后台翻的线程只有 512 KB 的栈。检查器会把每一层撑大好几倍，给它 2 MB
struct Job {
    const Bytes &file;
    kdxil::Shader shader;
    std::string error;
    bool fine = false;
};
void on_small_stack(Job &job)
{
    pthread_attr_t how;
    pthread_t thread;
    pthread_attr_init(&how), pthread_attr_setstacksize(&how, 2048 * 1024);
    pthread_create(&thread, &how, [](void *p) -> void * {
        Job &j = *(Job *)p;
        j.fine = kdxil::translate(j.file.data(), j.file.size(), j.shader, j.error) && j.shader.missing.empty();
        return nullptr;
    }, &job);
    pthread_join(thread, nullptr);
}

int main(int argc, char **argv)
{
    int bad = 0, count = 0;
    for (const Case &one : cases()) {
        count++;
        fflush(stdout);
        const pid_t child = fork();
        if (!child) {
            alarm(20);
            const rlimit most = { 6ull << 30, 6ull << 30 };
            setrlimit(RLIMIT_DATA, &most);
            const Bytes file = one.make();
            Job job = { file, {}, {} };
            on_small_stack(job);
            const auto &[_, shader, error, fine] = job;
            if (getenv("KEAINIE_SAY")) {
                printf("%s：%s %s", one.name.c_str(), fine ? "成" : "不成", error.c_str());
                for (const std::string &what : shader.missing) printf("；不会：%s", what.c_str());
                printf("\n");
            }
            fflush(stdout);
            _exit(fine != (one.name == "好的" || !one.name.compare(0, 9, "翻得成")) && one.name.compare(0, 5, "dx.op")); // 好的要翻得成，坏的要说不成（有些 dx.op 本来就没有别的参数）
        }
        int status = 0;
        rusage used = {};
        wait4(child, &status, 0, &used);
        if (status) bad++, printf("出事：%s（%s %d，内存 %ld MB）\n", one.name.c_str(), WIFSIGNALED(status) ? "信号" : "退出", WIFSIGNALED(status) ? WTERMSIG(status) : WEXITSTATUS(status), used.ru_maxrss >> 20);
    }
    printf("手造的 %d 样，出事 %d 样\n", count, bad);

    const int turns = argc > 1 ? atoi(argv[1]) : 0;
    unsigned long done = 0, fine = 0;
    double slowest = 0;
    for (int f = 2; f < argc; f++) {
        std::ifstream in(argv[f], std::ios::binary);
        const std::vector<char> whole((std::istreambuf_iterator<char>(in)), {});
        if (whole.size() < 64) continue;
        std::mt19937 dice((unsigned)f * 77);
        for (int t = 0; t < turns; t++) {
            std::vector<char> file = whole;
            for (unsigned hits = 1 + dice() % 4; hits; hits--) {
                const size_t at = dice() % (file.size() / 4) * 4;
                unsigned v;
                memcpy(&v, &file[at], 4);
                const unsigned ways[] = { v ^ 1u << dice() % 32, (unsigned)dice(), ~0u, 0, v + (int)(dice() % 5) - 2 };
                v = ways[dice() % 5];
                memcpy(&file[at], &v, 4);
            }
            if (t % 7 == 0) file.resize(32 + dice() % (file.size() - 32));
            if (const char *path = getenv("KEAINIE_LAST")) std::ofstream(path, std::ios::binary).write(file.data(), (std::streamsize)file.size()); // 崩了的话，就是这一份
            kdxil::Shader shader;
            std::string error;
            const auto start = std::chrono::steady_clock::now();
            fine += kdxil::translate(file.data(), file.size(), shader, error);
            const double took = std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count();
            if (took > 5) bad++, printf("慢：%s 第 %d 回 %.1f 秒\n", argv[f], t, took);
            slowest = std::max(slowest, took);
            done++;
        }
    }
    if (done) printf("改坏的 %lu 份，还翻得完的 %lu，最慢 %.2f 秒\n", done, fine, slowest);
    return bad != 0;
}
