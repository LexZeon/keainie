// SPDX-License-Identifier: MIT
// 微软 PeekMessageW、IsChild。给别的窗口积压同号投递，指定父窗查空、看队尾孙窗、
// 投给孙窗再取走。对照不指定窗口、只按号跳过积压。每批最后核对原投递的内容和次序。
#include <windows.h>
#include <stdio.h>

enum { TAG = WM_APP + 1, OTHER = TAG + 1 };
static HWND parent, grand, outside[8];

static HWND make(HWND up)
{
    return CreateWindowExW(0, L"STATIC", L"", up ? WS_CHILD : WS_POPUP, 0, 0, 20, 20,
                           up, NULL, GetModuleHandleW(NULL), NULL);
}

static int peek(HWND filter, UINT tag, UINT flags, HWND expected, unsigned seq)
{
    MSG m;
    if (!PeekMessageW(&m, filter, tag, tag, flags)) return expected == NULL;
    return expected && m.hwnd == expected && m.message == tag && m.wParam == seq;
}

static double ns(LARGE_INTEGER from, LARGE_INTEGER to, LONGLONG hz, unsigned n)
{
    return (to.QuadPart - from.QuadPart) * 1e9 / hz / n;
}

static int batch(unsigned count, unsigned windows, LONGLONG hz)
{
    unsigned n = count >= 1024 ? 24 : count >= 64 ? 600 : 5000;
    LARGE_INTEGER start, miss, any, number, hit, posted, cleared, taken;
    for (unsigned i = 0; i < count; ++i)
        if (!PostMessageW(outside[i % windows], TAG, i, 0)) return 1;
    QueryPerformanceCounter(&start);
    for (unsigned i = 0; i < n; ++i)
        if (!peek(parent, TAG, PM_NOREMOVE, NULL, 0)) return 2;
    QueryPerformanceCounter(&miss);
    for (unsigned i = 0; i < n; ++i)
        if (!peek(NULL, TAG, PM_NOREMOVE, count ? outside[0] : NULL, 0)) return 3;
    QueryPerformanceCounter(&any);
    for (unsigned i = 0; i < n; ++i)
        if (!peek(parent, OTHER, PM_NOREMOVE, NULL, 0)) return 4;
    QueryPerformanceCounter(&number);
    if (!PostMessageW(grand, TAG, count, 0)) return 5;
    QueryPerformanceCounter(&posted);
    for (unsigned i = 0; i < n; ++i)
        if (!peek(parent, TAG, PM_NOREMOVE, grand, count)) return 6;
    QueryPerformanceCounter(&hit);
    if (!peek(parent, TAG, PM_REMOVE, grand, count)) return 7;
    QueryPerformanceCounter(&cleared);
    for (unsigned i = 0; i < n; ++i)
        if (!PostMessageW(grand, TAG, i, 0) || !peek(parent, TAG, PM_REMOVE, grand, i)) return 8;
    QueryPerformanceCounter(&taken);
    for (unsigned i = 0; i < count; ++i)
        if (!peek(NULL, TAG, PM_REMOVE, outside[i % windows], i)) return 9;
    if (!peek(NULL, TAG, PM_REMOVE, NULL, 0)) return 10;
    printf("%u %u %.1f %.1f %.1f %.1f %.1f\n", count, windows, ns(start, miss, hz, n),
           ns(miss, any, hz, n), ns(any, number, hz, n), ns(posted, hit, hz, n), ns(cleared, taken, hz, n));
    return 0;
}

int main(void)
{
    LARGE_INTEGER hz;
    const unsigned sizes[] = {0, 1, 64, 4096};
    if (!QueryPerformanceFrequency(&hz)) return 11;
    parent = make(NULL);
    HWND child = make(parent);
    grand = make(child);
    if (!parent || !child || !grand || !IsChild(parent, grand)) return 12;
    for (unsigned i = 0; i < 8; ++i) {
        outside[i] = make(NULL);
        if (!outside[i] || IsChild(parent, outside[i])) return 13;
    }
    for (unsigned round = 0; round < 4; ++round)
        for (unsigned i = 0; i < sizeof sizes / sizeof *sizes; ++i)
            for (unsigned w = 1; w <= (sizes[i] >= 64 ? 8u : 1u); w *= 2) {
                int result = batch(sizes[i], w, hz.QuadPart);
                if (result) return result;
            }
    for (unsigned i = 0; i < 8; ++i) DestroyWindow(outside[i]);
    DestroyWindow(parent);
    return 0;
}
