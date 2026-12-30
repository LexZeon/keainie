/* SPDX-License-Identifier: MIT
 * D3DKMT 的键控互斥、共享资源的句柄（文档「D3DKMTCreateKeyedMutex2」「D3DKMTAcquireKeyedMutex」「D3DKMTShareObjects」）：Direct3D 的共享贴图底下走的就是这几样。
 * 结构照 learn.microsoft.com 的 d3dkmthk.h 文档写的，只问状态码、附带的数据、谁拿着 */
#include <windows.h>
#include <stdio.h>
#include <string.h>
typedef unsigned long long U64;
typedef struct { U64 InitialValue; UINT hSharedHandle, hKeyedMutex; void *data; UINT size; UINT flags; } Create2;
typedef struct { U64 InitialValue; UINT hSharedHandle, hKeyedMutex; } Create1;
typedef struct { UINT hSharedHandle, hKeyedMutex; void *data; UINT size; } Open2;
typedef struct { UINT hKeyedMutex; U64 Key; LARGE_INTEGER *timeout; U64 Fence; } Acquire;
typedef struct { UINT hKeyedMutex; U64 Key, Fence; } Release;
typedef struct { HANDLE h; UINT hKeyedMutex; void *data; UINT size; } FromNt;
typedef struct { HANDLE h; UINT hDevice, size[1]; } Q;
typedef LONG(WINAPI *Fn)(void *); typedef LONG(WINAPI *Share)(UINT, const UINT *, void *, DWORD, HANDLE *);
static Fn create1, create2, open2, destroy, acquire, release, fromNt; static Share share; static HMODULE g;
static Fn fn(const char *n) { Fn f = (Fn)(void *)GetProcAddress(g, n); if (!f) { printf("no %s\n", n); ExitProcess(1); } return f; }
static UINT opened(const char *n, UINT global, UINT size, UINT fill) {
    char b[64]; memset(b, 'z', sizeof b); Open2 o = { global, 0x5a5a, b, size }; LONG s = open2(&o);
    printf("%s %08lx %s size %u data %.6s\n", n, s, o.hKeyedMutex == 0x5a5a ? "untouched" : o.hKeyedMutex ? "some" : "zero", o.size, b); (void)fill; return s ? 0 : o.hKeyedMutex;
}
static void take(const char *n, UINT m, U64 key, int ms) {
    LARGE_INTEGER t; t.QuadPart = -(LONGLONG)ms * 10000; Acquire a = { m, key, ms < 0 ? 0 : &t, 0x77 }; ULONGLONG t0 = GetTickCount64(); LONG s = acquire(&a); ULONGLONG d = GetTickCount64() - t0;
    printf("%s %08lx fence %llx %s\n", n, s, a.Fence, d + 20 < (ULONGLONG)(ms > 0 ? ms : 0) || ms <= 0 ? "at once" : "waited");
}
static void give(const char *n, UINT m, U64 key, U64 fence) { Release r = { m, key, fence }; printf("%s %08lx\n", n, release(&r)); }
static void drop(const char *n, UINT m) { UINT d = m; printf("%s %08lx\n", n, destroy(&d)); }
static UINT M; static DWORD WINAPI thread(void *p) { if (p) give("another thread gives", M, 1, 9); else take("another thread takes", M, 1, 0); return 0; }
static void on_thread(void *p) { HANDLE t = CreateThread(0, 0, thread, p, 0, 0); WaitForSingleObject(t, 5000); CloseHandle(t); }
static DWORD WINAPI late(void *p) { Sleep(80); give("late giver", *(UINT *)p, 5, 50); return 0; }
int main(void) {
    setvbuf(stdout, 0, _IONBF, 0); g = LoadLibraryA("gdi32"); create1 = fn("D3DKMTCreateKeyedMutex"); create2 = fn("D3DKMTCreateKeyedMutex2"); open2 = fn("D3DKMTOpenKeyedMutex2"); destroy = fn("D3DKMTDestroyKeyedMutex"); acquire = fn("D3DKMTAcquireKeyedMutex"); release = fn("D3DKMTReleaseKeyedMutex"); fromNt = fn("D3DKMTOpenKeyedMutexFromNtHandle"); share = (Share)(void *)fn("D3DKMTShareObjects");
    char data[] = "hello"; Create2 c = { 3, 0x5a5a, 0x5a5a, data, 6, 0 }; LONG s = create2(&c); UINT a = c.hKeyedMutex, G = c.hSharedHandle; printf("create %08lx global low bits %x top %x local low bits %x top %x\n", s, G & 0x3f, G >> 30, a & 0x3f, a >> 30); if (s) return 1;
    UINT b = opened("open", G, 6, 0), x = opened("open, more room", G, 64, 0); if (x) drop("drop", x); x = opened("open, less room", G, 3, 0); if (x) drop("drop", x); x = opened("open, no room", G, 0, 0); if (x) drop("drop", x);
    Open2 o = { G, 0x5a5a, 0, 6 }; printf("open, nowhere %08lx\n", open2(&o)); opened("open a local one", a, 6, 0); opened("open 0", 0, 6, 0); opened("open nonsense", 0x4ffff002, 6, 0);
    take("wrong key", a, 0, 0); take("wrong key 60", a, 0, 60); take("first", a, 3, 0); take("the same again", a, 3, 0); take("the other", b, 3, 0); take("the other 60", b, 3, 60); give("the other gives", b, 4, 7); give("gives", a, 4, 7); give("gives again", a, 4, 8);
    take("old key", b, 3, 0); take("new key", b, 4, 0); give("lower fence", b, 1, 2); take("after it", a, 1, 0); give("back", a, 1, 8);
    M = a; on_thread(0); take("main has it too", b, 1, 0); give("main gives what the thread took", a, 1, 11); take("main takes", a, 1, 0); on_thread((void *)1); take("after another thread gave", b, 1, 0); give("gives", b, 9, 12);
    take("for the late one", a, 9, 0); HANDLE t = CreateThread(0, 0, late, &a, 0, 0); take("waits forever", b, 5, -1); WaitForSingleObject(t, 5000); give("gives", b, 5, 13);
    { LARGE_INTEGER z; FILETIME f; GetSystemTimeAsFileTime(&f); z.LowPart = f.dwLowDateTime; z.HighPart = f.dwHighDateTime; z.QuadPart += 600000; Acquire q = { a, 0, &z, 0x77 }; ULONGLONG t0 = GetTickCount64(); s = acquire(&q); printf("absolute time %08lx waited %d\n", s, GetTickCount64() - t0 >= 40); }
    take("takes and goes", a, 5, 0); drop("drop the owner's", a); take("after the owner went", b, 5, 0); take("another key", b, 6, 0); take("another key 60", b, 6, 60); give("gives", b, 5, 1); take("again", b, 5, 0); x = opened("open an abandoned one", G, 6, 0); take("it", x, 5, 0); if (x) drop("drop", x);
    drop("drop", b); drop("drop again", b); drop("drop 0", 0); drop("drop the global one", G); opened("nobody has it", G, 6, 0); take("nobody's", b, 5, 0); give("nobody's gives", b, 5, 0);
    Create1 c1 = { 0, 0, 0 }; s = create1(&c1); printf("old create %08lx %d %d\n", s, !!c1.hSharedHandle, !!c1.hKeyedMutex); x = opened("open it", c1.hSharedHandle, 6, 0); if (x) drop("drop", x); x = opened("open it, no room", c1.hSharedHandle, 0, 0); if (x) drop("drop", x); drop("drop", c1.hKeyedMutex);
    Create2 n = { 0, 0x5a5a, 0x5a5a, data, 6, 1 }; s = create2(&n); printf("NT shared %08lx global %x local %d\n", s, n.hSharedHandle, n.hKeyedMutex != 0x5a5a && n.hKeyedMutex); struct { ULONG l; HANDLE r; void *n; ULONG a; void *sd, *q; } at = { sizeof at, 0, 0, 0, 0, 0 }; HANDLE h = (HANDLE)1; UINT m = n.hKeyedMutex;
    s = share(1, &m, &at, 0x10000000, &h); printf("share a mutex alone %08lx %d\n", s, h != (HANDLE)1); s = share(0, &m, &at, 0x10000000, &h); printf("share none %08lx\n", s); m = c.hKeyedMutex; s = share(1, &m, &at, 0x10000000, &h); printf("share nothing %08lx\n", s); if (n.hKeyedMutex) drop("drop", n.hKeyedMutex);
    HANDLE e = CreateEventA(0, 0, 0, 0); char buf[8]; FromNt f = { e, 0x5a5a, buf, 6 }; printf("from an event %08lx\n", fromNt(&f)); f.h = 0; printf("from null %08lx\n", fromNt(&f));
    return 0;
}
