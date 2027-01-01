/* Waiting for the compositor's next tick: what it answers for a tick, a handle, a time limit
   and wrong arguments, and how far apart the ticks are.
   SPDX-License-Identifier: LGPL-2.1-or-later */
#include <windows.h>
#include <stdio.h>
#include <string.h>

typedef DWORD (WINAPI *wait_fn)(UINT count, const HANDLE *handles, DWORD timeout);
typedef HRESULT (WINAPI *boost_fn)(BOOL enable);
typedef HRESULT (WINAPI *flush_fn)(void);
static wait_fn wait_clock;
static boost_fn boost;
static LARGE_INTEGER hz;

static double now(void) { LARGE_INTEGER t; QueryPerformanceCounter(&t); return t.QuadPart * 1000.0 / hz.QuadPart; }

static void answers(void)
{
    HANDLE h[70]; DWORD r; int i;
    for (i = 0; i < 70; i++) h[i] = CreateEventW(NULL, TRUE, FALSE, NULL);
    SetLastError(0xdead);
    r = wait_clock(0, NULL, INFINITE); printf("no handles, forever: %lx error %lx\n", r, GetLastError());
    r = wait_clock(0, NULL, 1000); printf("no handles, a second: %lx\n", r);
    r = wait_clock(0, h, 1000); printf("none, but a list: %lx\n", r);
    r = wait_clock(1, h, 1000); printf("one, not set: %lx\n", r);
    r = wait_clock(3, h, 1000); printf("three, not set: %lx\n", r);
    SetEvent(h[1]);
    r = wait_clock(3, h, 1000); printf("three, second set: %lx\n", r);
    r = wait_clock(1, h, 1000); printf("one, second set: %lx\n", r);
    SetEvent(h[0]);
    r = wait_clock(3, h, 1000); printf("three, first two set: %lx\n", r);
    r = wait_clock(3, h, 0); printf("three, first two set, no time: %lx\n", r);
    ResetEvent(h[0]); ResetEvent(h[1]);
    SetLastError(0xdead);
    r = wait_clock(1, NULL, 100); printf("one, no list: %lx error %lx\n", r, GetLastError());
    SetLastError(0xdead);
    { HANDLE bad = (HANDLE)0x7ffffff0; r = wait_clock(1, &bad, 100); printf("a bad handle: %lx error %lx\n", r, GetLastError()); }
    SetLastError(0xdead);
    { HANDLE none = NULL; r = wait_clock(1, &none, 100); printf("an empty handle: %lx error %lx\n", r, GetLastError()); }
    SetLastError(0xdead);
    { HANDLE two[2] = {h[0], h[0]}; r = wait_clock(2, two, 100); printf("one twice: %lx error %lx\n", r, GetLastError()); }
    for (i = 30; i <= 34; i++)
    {
        SetLastError(0xdead);
        r = wait_clock(i, h, 100); printf("%d handles: %lx error %lx\n", i, r, GetLastError());
    }
    { HANDLE self = GetCurrentProcess(); r = wait_clock(1, &self, 100); printf("the process itself: %lx\n", r); }
    { HANDLE m = CreateMutexW(NULL, FALSE, NULL); r = wait_clock(1, &m, 100); printf("a free mutex: %lx, let go %d\n", r, ReleaseMutex(m)); }
    { HANDLE a = CreateEventW(NULL, FALSE, TRUE, NULL); r = wait_clock(1, &a, 100); printf("an event that resets: %lx, still set %d\n", r, WaitForSingleObject(a, 0) == 0); }
}

static void CALLBACK apc(ULONG_PTR p) { printf("(called %d) ", (int)p); }

static void limits(void)
{
    HANDLE h = CreateEventW(NULL, TRUE, FALSE, NULL); DWORD r; int i, none = 0, tick = 0, other = 0;
    wait_clock(0, NULL, 1000);
    for (i = 0; i < 50; i++) { r = wait_clock(1, &h, 0); if (r == WAIT_TIMEOUT) none++; else if (r == 1) tick++; else other++; }
    printf("no time at all: ran out %s, ticked %s, else %d\n", none ? "yes" : "no", tick ? "yes" : "no", other);
    r = wait_clock(0, NULL, 0); printf("no handles, no time: %s\n", r == WAIT_TIMEOUT ? "ran out" : r == 0 ? "ticked" : "else");
    QueueUserAPC(apc, GetCurrentThread(), 1);
    r = wait_clock(0, NULL, 200); printf("a call waiting: %lx\n", r);
    SleepEx(0, TRUE); printf("then\n");
}

static void pace(void)
{
    double t[121]; int i; double lo = 1e9, hi = 0;
    for (i = 0; i < 121; i++) { wait_clock(0, NULL, 1000); t[i] = now(); }
    for (i = 1; i < 121; i++) { double d = t[i] - t[i - 1]; if (d < lo) lo = d; if (d > hi) hi = d; }
    printf("- 120 ticks in %.1f ms, least %.2f, most %.2f\n", t[120] - t[0], lo, hi);
    printf("- about 120 ticks in two seconds: %d\n", t[120] - t[0] > 1700 && t[120] - t[0] < 2300);
    /* work that takes a third of a tick does not make the ticks further apart */
    { double a = now(); for (i = 0; i < 60; i++) { double w = now(); while (now() - w < 5) ; wait_clock(0, NULL, 1000); }
      a = now() - a; printf("- with work: %.1f ms\n", a); printf("- with work about a second: %d\n", a > 850 && a < 1150); }
    { double a; Sleep(100); a = now(); wait_clock(0, NULL, 1000); wait_clock(0, NULL, 1000); a = now() - a; printf("- after a rest, two ticks: %.1f ms\n", a); printf("- a tick missed is not kept: %d\n", a > 8 && a < 40); }
}

static DWORD WINAPI other(void *p) { int i, n = 0; for (i = 0; i < 60; i++) if (wait_clock(0, NULL, 1000) == 0) n++; *(double *)p = now(); return n; }

static void threads(void)
{
    HANDLE t[4]; double end[4]; DWORD n, i;
    for (i = 0; i < 4; i++) t[i] = CreateThread(NULL, 0, other, &end[i], 0, NULL);
    WaitForMultipleObjects(4, t, TRUE, 10000);
    for (i = 0; i < 4; i++) { GetExitCodeThread(t[i], &n); printf("thread %lu: %lu ticks\n", i, n); }
}

static void boosting(void)
{
    HRESULT hr;
    if (!boost) { printf("none\n"); return; }
    hr = boost(TRUE); printf("on %lx\n", hr); hr = boost(TRUE); printf("on again %lx\n", hr);
    hr = boost(FALSE); printf("off %lx\n", hr); hr = boost(FALSE); printf("off again %lx\n", hr); hr = boost(FALSE); printf("off once more %lx\n", hr);
    hr = boost(5); printf("five %lx\n", hr); hr = boost(FALSE); printf("off %lx\n", hr);
}

int main(int argc, char **argv)
{
    HMODULE m = LoadLibraryW(L"dcomp.dll");
    const char *what = argc > 1 && *argv[1] ? argv[1] : "answers";
    setvbuf(stdout, 0, _IONBF, 0); QueryPerformanceFrequency(&hz);
    wait_clock = (wait_fn)(void *)GetProcAddress(m, "DCompositionWaitForCompositorClock");
    boost = (boost_fn)(void *)GetProcAddress(m, "DCompositionBoostCompositorClock");
    if (!wait_clock) { printf("no such function\n"); return 0; }
    if (!strcmp(what, "answers")) answers();
    if (!strcmp(what, "limits")) limits();
    if (!strcmp(what, "pace")) pace();
    if (!strcmp(what, "threads")) threads();
    if (!strcmp(what, "boost")) boosting();
    return 0;
}
