/* SPDX-License-Identifier: MIT */
/* 线程本地存储（TlsAlloc 这一套）直接从 gs 读写：头 64 格在 gs:0x1480 起，再往后的在 gs:0x1780 指着的那一块。
 * Mono 编出来的代码这样取（mono/mini/mini-amd64.c 的 mono_amd64_emit_tls_get，MIT），用 Mono 的 Unity 游戏都靠它；
 * Go 的运行时自己往里写（runtime/sys_windows_amd64.s 的 wintls，BSD）。
 * 号码、地址每回不一样，只答对不对得上。 */
#include <stdint.h>
#include <stdio.h>
#include <windows.h>

static void *slot(DWORD n) {
    void *v;
    __asm__ volatile("movq %%gs:0x1480(,%1,8),%0" : "=r"(v) : "r"((uint64_t)n));
    return v;
}
static void put(DWORD n, void *v) { __asm__ volatile("movq %0,%%gs:0x1480(,%1,8)" : : "r"(v), "r"((uint64_t)n)); }
static void **more(void) {
    void **v;
    __asm__ volatile("movq %%gs:0x1780,%0" : "=r"(v));
    return v;
}
static void answer(const char *what, long long v) { printf("GsTls/%s\t%lld\n", what, v); }

static DWORD a, b, far_;
static HANDLE go, done;
static void step(void) { SetEvent(go); WaitForSingleObject(done, INFINITE); }
static void back(void) { SetEvent(done); WaitForSingleObject(go, INFINITE); }

static DWORD WINAPI other(void *arg) {
    (void)arg;
    WaitForSingleObject(go, INFINITE);
    answer("new_thread_near", (long long)slot(a));
    answer("new_thread_more", more() ? (long long)more()[far_ - 64] : 0);
    TlsSetValue(a, (void *)0x222);
    TlsSetValue(b, (void *)0x333);
    answer("other_a", (long long)slot(a));
    answer("other_b", (long long)slot(b));
    back(); /* 主线程看自己的、放掉 b */
    answer("freed_elsewhere", (long long)slot(b));
    answer("freed_elsewhere_get", (long long)TlsGetValue(b));
    answer("kept", (long long)slot(a));
    back(); /* 主线程又要到一格 */
    answer("taken_again_elsewhere", (long long)slot(b));
    SetEvent(done);
    return 0;
}

static DWORD WINAPI dirty(void *arg) {
    for (DWORD i = 40; i < 64; i++) if (TlsSetValue(i, arg) && slot(i) != arg) return 1;
    return 0;
}
static DWORD WINAPI clean(void *arg) {
    (void)arg;
    DWORD left = 0;
    for (DWORD i = 40; i < 64; i++) left += slot(i) != 0;
    return left;
}
static DWORD run(LPTHREAD_START_ROUTINE f, void *arg) {
    DWORD code = 0;
    HANDLE t = CreateThread(NULL, 0, f, arg, 0, NULL);
    WaitForSingleObject(t, INFINITE);
    GetExitCodeThread(t, &code);
    CloseHandle(t);
    return code;
}

int main(void) {
    static DWORD many[200];
    int n = 0;
    a = TlsAlloc();
    b = TlsAlloc();
    go = CreateEventW(NULL, FALSE, FALSE, NULL);
    done = CreateEventW(NULL, FALSE, FALSE, NULL);
    answer("near", a < 64 && b < 64);
    answer("fresh", (long long)slot(a));
    TlsSetValue(a, (void *)0x111);
    answer("set", (long long)slot(a));
    answer("set_neighbour", (long long)slot(b));
    /* 隔着系统调用、分配内存、等一会儿还在 */
    VirtualFree(VirtualAlloc(NULL, 65536, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE), 0, MEM_RELEASE);
    Sleep(20);
    answer("set_later", (long long)slot(a));
    put(a, (void *)0x444);
    answer("written_get", (long long)TlsGetValue(a));
    Sleep(1);
    answer("written_later", (long long)slot(a));
    TlsSetValue(a, NULL);
    answer("cleared", (long long)slot(a));
    TlsSetValue(a, (void *)0x111);
    /* 第 64 格以后 */
    do many[n] = TlsAlloc(); while (many[n++] < 64);
    far_ = many[n - 1];
    answer("more_before", more() != NULL);
    TlsSetValue(far_, (void *)0x555);
    answer("more_after", more() != NULL);
    answer("more_set", more() ? (long long)more()[far_ - 64] : -1);
    HANDLE t = CreateThread(NULL, 0, other, NULL, 0, NULL);
    step();
    answer("mine_kept", (long long)slot(a));
    TlsSetValue(b, (void *)0x666);
    TlsFree(b);
    answer("freed", (long long)slot(b));
    step();
    TlsAlloc();
    answer("taken_again", (long long)slot(b));
    step();
    WaitForSingleObject(t, INFINITE);
    /* 前一条线程留下的，后一条看不见 */
    int bad = 0, left = 0;
    for (int i = 0; i < 20; i++) bad += run(dirty, (void *)0x777), left += run(clean, NULL);
    answer("threads_set", bad);
    answer("threads_left", left);
    puts("END");
    return 0;
}
