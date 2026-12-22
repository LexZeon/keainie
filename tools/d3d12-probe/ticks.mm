// SPDX-License-Identifier: MIT
// 压时间戳的账（ticks.sh 编、跑）：几条线程各当一条队列，乱着交长短列表（采时间、拷贝、一大串只改状态的），每回末尾把时间戳解析到
// 回读缓冲和默认堆，数自己队列里的时刻倒退几次、是 0 的几次。比对的题按固定的次序交，几条队列正好插进来的那种错考不到，靠这个。
//   ticks <几条线程> <多少秒>
// 回读的倒退、是 0、没做成有一样不是 0 就退出 1；默认堆的倒退只打数，不算错（同一张列表里解析完马上拷走，偶尔读到旧数，BACKLOG B125）。
#include "gpu.mm"
#include <random>
#include <thread>
#include <unistd.h>
static std::atomic<int> rounds{0}, backward{0}, zero{0}, hidden_back{0}, failed{0};
struct List {
    std::vector<uint8_t> bytes;
    template <class T> void add(uint32_t op, T t, const void *more = nullptr, uint32_t extra = 0)
    {
        t.head.op = op, t.head.bytes = (uint32_t)sizeof t + extra;
        bytes.insert(bytes.end(), (uint8_t *)&t, (uint8_t *)&t + sizeof t);
        if (extra) bytes.insert(bytes.end(), (const uint8_t *)more, (const uint8_t *)more + extra);
    }
};
static void queue_thread(int t, double until)
{
    std::mt19937 r((unsigned)t * 7919 + 1);
    const uint64_t BIG = 32 << 20;
    struct kgpu_buffer_create a = {}, b = {}, back = {}, dark = {};
    a.bytes = b.bytes = BIG, back.bytes = dark.bytes = 4096, back.cpu_visible = 1;
    buffer_create(&a), buffer_create(&b), buffer_create(&back), buffer_create(&dark);
    struct kgpu_query_heap_create heap = { KGPU_QUERY_TIMESTAMP, 64, 0 };
    query_heap_create(&heap);
    uint64_t last = 0;
    while (CFAbsoluteTimeGetCurrent() < until) @autoreleasepool {
        uint32_t n = 0;
        const int lists = 3 + (int)(r() % 6);
        for (int l = 0; l <= lists; l++) {
            List s;
            if (l < lists) {
                const int parts = 1 + (int)(r() % 3);
                for (int p = 0; p < parts; p++) {
                    const unsigned what = r() % 10;
                    if (what < 4) {
                        const uint64_t bytes = r() % 3 ? 256 : BIG;
                        s.add(KGPU_OP_COPY_BUFFER, (struct kgpu_op_copy_buffer){ {}, b.buffer, a.buffer, 0, 0, bytes });
                    } else if (what < 7) {
                        const int many = r() % 3 ? 40 : 20000;
                        for (int i = 0; i < many; i++) s.add(KGPU_OP_BLEND_FACTOR, (struct kgpu_op_blend_factor){ {}, { (float)(i & 1) } });
                    }
                    if (n < 60) s.add(KGPU_OP_QUERY, (struct kgpu_op_query){ {}, heap.heap, 0, n++ });
                }
            } else {
                s.add(KGPU_OP_RESOLVE_QUERY, (struct kgpu_op_resolve_query){ {}, heap.heap, back.buffer, 0, 0, n, 0, 0 });
                s.add(KGPU_OP_RESOLVE_QUERY, (struct kgpu_op_resolve_query){ {}, heap.heap, dark.buffer, 0, 0, n, 0, 0 });
                s.add(KGPU_OP_COPY_BUFFER, (struct kgpu_op_copy_buffer){ {}, back.buffer, dark.buffer, 2048, 0, 512 });
            }
            struct kgpu_execute e = {};
            e.stream = (uint64_t)s.bytes.data(), e.bytes = s.bytes.size(), e.after = last;
            execute(&e);
            if ((e.error || e.hung) && failed++ < 2) printf("没做成：命令 %u %s\n", e.error, e.error_why);
            if (e.ticket > last) last = e.ticket;
        }
        struct kgpu_wait w = { last, 0, 0 };
        wait_idle(&w);
        const uint64_t *v = (const uint64_t *)back.contents;
        for (uint32_t i = 0; i < n; i++) zero += !v[i], backward += i && v[i] < v[i - 1], hidden_back += i && v[256 + i] < v[256 + i - 1];
        rounds++;
    }
}
int main(int argc, char **argv)
{
    const double until = CFAbsoluteTimeGetCurrent() + (argc > 2 ? atof(argv[2]) : 10);
    std::vector<std::thread> all;
    for (int i = 0; i < (argc > 1 ? atoi(argv[1]) : 2); i++) all.emplace_back(queue_thread, i, until);
    for (auto &one : all) one.join();
    printf("%d 回：回读的倒退 %d、是 0 的 %d；默认堆的倒退 %d；没做成 %d\n", rounds.load(), backward.load(), zero.load(), hidden_back.load(), failed.load());
    fflush(stdout);
    _exit(!rounds || backward || zero || failed); // 库里的后台线程还在，不等它们收拾
}
