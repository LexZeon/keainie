// SPDX-License-Identifier: MIT
// 编译：x86_64-w64-mingw32-gcc -O1 -static（32 位的换 i686-）
// 一个小窗口里乱来：带上下限要内存和占位、从上往下、带对齐、放视图、把占位切开、放掉一截再要（文档「VirtualAlloc2」「MapViewOfFile3」
// 「VirtualFree」「MEM_ADDRESS_REQUIREMENTS」）。每一回打做了什么、答什么、放在窗口的第几页；窗口是现挑的一段空地，所以只打偏移
#include <windows.h>
#include <stdio.h>
typedef LONG NTS;
typedef struct { DWORD64 type, value; } EXT;
typedef struct { PVOID low, high; SIZE_T align; } REQ;
static NTS (WINAPI *pAlloc)(HANDLE, PVOID *, SIZE_T *, ULONG, ULONG, void *, ULONG);
static NTS (WINAPI *pFree)(HANDLE, PVOID *, SIZE_T *, ULONG);
static NTS (WINAPI *pMap)(HANDLE, HANDLE, PVOID *, LARGE_INTEGER *, SIZE_T *, ULONG, ULONG, void *, ULONG);
static NTS (WINAPI *pUnmap)(HANDLE, PVOID, ULONG);
#define HOLD 0x40000 /* MEM_RESERVE_PLACEHOLDER */
#define KEEP 2       /* MEM_PRESERVE_PLACEHOLDER */
#define PAGES 96     /* 窗口六格 */
static char *W; static HANDLE sec; static DWORD64 seed;
static struct { int at, count, kind; } b[PAGES]; static int blocks; /* kind：0 内存，1 占位，2 视图 */
static int rnd(int below) { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; return (int)((seed >> 20) % (unsigned)below); }
static NTS ask(int kind, int count, int low, int high, int align, int top, int *at) {
    REQ r = { W + low * 0x1000, W + high * 0x1000 - 1, (SIZE_T)align * 0x1000 }; EXT e = { 1, (DWORD64)(ULONG_PTR)&r };
    PVOID p = 0; SIZE_T n = (SIZE_T)count * 0x1000; LARGE_INTEGER o = {{0}}; NTS s;
    if (kind == 2 && align == 16) r.align = 0; /* 视图不收对齐，连 64 KB 也不收 */
    if (kind == 2) s = pMap(sec, (HANDLE)-1, &p, &o, &n, top ? MEM_TOP_DOWN : 0, PAGE_READWRITE, &e, 1);
    else s = pAlloc((HANDLE)-1, &p, &n, MEM_RESERVE | (kind ? HOLD : MEM_COMMIT) | (top ? MEM_TOP_DOWN : 0), kind ? PAGE_NOACCESS : PAGE_READWRITE, &e, 1);
    *at = s ? -1 : (int)(((char *)p - W) / 0x1000); return s; }
static NTS drop(int i) { PVOID p = W + b[i].at * 0x1000; SIZE_T n = 0; NTS s = b[i].kind == 2 ? pUnmap((HANDLE)-1, p, 0) : pFree((HANDLE)-1, &p, &n, MEM_RELEASE); b[i] = b[--blocks]; return s; }
static NTS cut(int i, int first) { PVOID p = W + b[i].at * 0x1000; SIZE_T n = (SIZE_T)first * 0x1000; return pFree((HANDLE)-1, &p, &n, MEM_RELEASE | KEEP); }
static int window(void) { W = VirtualAlloc(0, 0x800000, MEM_RESERVE, PAGE_NOACCESS); if (!W) return 0; VirtualFree(W, 0, MEM_RELEASE); W = (char *)(((ULONG_PTR)W + 0x3fffff) & ~(ULONG_PTR)0xfffff); return 1; }
/* 占住 count 页，切掉头 first 页放掉，后面一截留着 */
static void split(int count, int first) { int at; ask(1, count, 0, PAGES, 16, 0, &at); b[0].at = at; b[0].count = count; b[0].kind = 1; blocks = 1; cut(0, first); drop(0); blocks = 0; }
static void clean(int at) { PVOID p = W + at * 0x1000; SIZE_T n = 0; pFree((HANDLE)-1, &p, &n, MEM_RELEASE); }
int main(int argc, char **argv) {
    HMODULE nt = GetModuleHandleA("ntdll.dll"); int rounds = argc > 1 ? atoi(argv[1]) : 60, at; NTS s;
    pAlloc = (void *)GetProcAddress(nt, "NtAllocateVirtualMemoryEx"); pFree = (void *)GetProcAddress(nt, "NtFreeVirtualMemory");
    pMap = (void *)GetProcAddress(nt, "NtMapViewOfSectionEx"); pUnmap = (void *)GetProcAddress(nt, "NtUnmapViewOfSectionEx");
    sec = CreateFileMappingA(INVALID_HANDLE_VALUE, 0, PAGE_READWRITE, 0, PAGES * 0x1000, 0);
    if (!window()) { printf("没有地方\n"); return 1; }
    split(3, 2); s = ask(0, 1, 0, 16, 16, 1, &at); printf("Mix/front_top_down %08lx %d\n", (long)s, at); fflush(stdout); if (!s) clean(at);
    s = ask(0, 2, 0, 2, 16, 0, &at); printf("Mix/front_exact %08lx %d\n", (long)s, at); fflush(stdout); if (!s) clean(at);
    s = ask(0, 1, 0, 16, 16, 0, &at); printf("Mix/front_loose %08lx %d\n", (long)s, at); fflush(stdout); if (!s) clean(at);
    s = ask(0, 3, 0, 16, 16, 1, &at); printf("Mix/front_too_big %08lx %d\n", (long)s, at); fflush(stdout); if (!s) clean(at);
    { PVOID v = 0; s = ask(2, 2, 0, 16, 16, 1, &at); printf("Mix/front_view_top_down %08lx %d\n", (long)s, at); if (!s) { v = W + at * 0x1000; pUnmap((HANDLE)-1, v, 0); } }
    clean(2);
    for (int r = 0; r < rounds; r++) {
        seed = 0x9e3779b97f4a7c15ull * (r + 1); blocks = 0; printf("Mix/%d", r);
        for (int step = 0; step < 24; step++) {
            int what = rnd(5), i = rnd(blocks ? blocks : 1);
            if (what == 0 && blocks) { int p = b[i].at; s = drop(i); printf(" -%d:%lx", p, (long)s); }
            else if (what == 1 && blocks && b[i].kind == 1 && b[i].count > 1) {
                int first = 1 + rnd(b[i].count - 1); s = cut(i, first); printf(" /%d+%d:%lx", b[i].at, first, (long)s);
                if (!s) { b[blocks].at = b[i].at + first; b[blocks].count = b[i].count - first; b[blocks++].kind = 1; b[i].count = first; }
            } else {
                int kind = rnd(3), most = rnd(3), count = 1 + rnd(most == 0 ? 4 : most == 1 ? 20 : 40), align = 16 << (rnd(4) % 3), low = rnd(6) * 16, high = 1 + rnd(PAGES), top = rnd(2);
                if (low + count > high || blocks > 40) continue;
                s = ask(kind, count, low, high, align, top, &at); printf(" %c%d[%d,%d)%s%s=", "mpv"[kind], count, low, high, align == 16 ? "" : align == 32 ? "a2" : "a4", top ? "t" : "");
                if (s) printf("%lx", (long)s); else { printf("%d", at); b[blocks].at = at; b[blocks].count = count; b[blocks++].kind = kind; }
            }
        }
        printf("\n"); fflush(stdout);
        while (blocks) drop(blocks - 1);
    }
    printf("done\n"); return 0;
}
