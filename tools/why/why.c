/* SPDX-License-Identifier: MIT
 * why.exe [-b 函数名]… [-w 函数名 -i 模块名] 程序 [参数…]
 * 开着调试跑一个 64 位程序：每次异常、调试话都打印，点名的导出函数每叫一次打印前四个参数、谁叫的，退出时的码。
 * 函数名写「dll!函数」只在那个 dll 里找；后面加「:n」只打印前 n 次；加「+」连调用栈一起；加「>n」只在栈比这条线程头一回撞上断点时深了 n KB 才打印一次，连调用栈（查没完没了地套着叫）；加「=」等它回来，打印答什么、每个参数指着的头 72 个字节。只看，不改程序做的事。
 * -w、-i 一起用：等 -w 那个函数头一回被叫，从那一刻起，-i 那个模块往外叫的每个函数都打印参数和答案。 */
#include <windows.h>
#include <dbghelp.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>

struct brk { char dll[64], name[96]; int left, stack, back, deep; };
static struct brk want[256]; static int wants;
struct set { DWORD64 at; unsigned char was; int which; char dll[64]; };   /* which：-1 等它回来，-2 是 -i 那一种 */
static struct set sets[4096]; static char *arm, *whose; static DWORD64 lo, hi; static int count;
static struct { DWORD64 at, size; char name[128]; } mods[512]; static int modn;
static struct { DWORD id; HANDLE h; int redo, from; DWORD64 ret, sp, high, arg[12]; char call[160]; } threads[1024]; static int threadn;
static HANDLE proc;

static const char *where(DWORD64 a)
{
    static char out[4][320]; static int turn; char *o = out[turn++ & 3]; int i;
    char buf[sizeof(SYMBOL_INFO) + 256]; SYMBOL_INFO *s = (SYMBOL_INFO *)buf; DWORD64 off = 0;
    for (i = 0; i < modn; i++) if (a >= mods[i].at && a < mods[i].at + mods[i].size) {
        memset(buf, 0, sizeof buf); s->SizeOfStruct = sizeof(SYMBOL_INFO); s->MaxNameLen = 200;
        if (SymFromAddr(proc, a, &off, s) && s->Name[0] && off < 0x4000) sprintf(o, "%s!%.200s+%llx (+%llx)", mods[i].name, s->Name, off, a - mods[i].at);
        else sprintf(o, "%s+%llx", mods[i].name, a - mods[i].at);
        return o;
    }
    sprintf(o, "%llx", a); return o;
}
static HANDLE thread(DWORD id) { int i; for (i = 0; i < threadn; i++) if (threads[i].id == id) return threads[i].h; return NULL; }
static void stack(HANDLE t, const CONTEXT *at, int most)
{
    CONTEXT c = *at; STACKFRAME64 f; int i; memset(&f, 0, sizeof f);
    f.AddrPC.Offset = c.Rip; f.AddrStack.Offset = c.Rsp; f.AddrFrame.Offset = c.Rbp; f.AddrPC.Mode = f.AddrStack.Mode = f.AddrFrame.Mode = AddrModeFlat;
    for (i = 0; i < most && StackWalk64(IMAGE_FILE_MACHINE_AMD64, proc, t, &f, &c, NULL, SymFunctionTableAccess64, SymGetModuleBase64, NULL) && f.AddrPC.Offset; i++) printf("      %s\n", where(f.AddrPC.Offset));
}
static void put(DWORD64 a, unsigned char b) { DWORD old; SIZE_T n; VirtualProtectEx(proc, (void *)a, 1, PAGE_EXECUTE_READWRITE, &old); WriteProcessMemory(proc, (void *)a, &b, 1, &n); VirtualProtectEx(proc, (void *)a, 1, old, &old); FlushInstructionCache(proc, (void *)a, 1); }
static void get(DWORD64 a, void *to, SIZE_T n) { SIZE_T got; memset(to, 0, n); ReadProcessMemory(proc, (void *)a, to, n, &got); }

/* 导出表里找点名的函数，写上断点 */
static void loaded(DWORD64 base, HANDLE file)
{
    IMAGE_DOS_HEADER d; IMAGE_NT_HEADERS64 h; IMAGE_EXPORT_DIRECTORY e; char path[MAX_PATH] = "", *name; DWORD i; int k; DWORD *names; WORD *ord; DWORD *fun;
    if (file) GetFinalPathNameByHandleA(file, path, sizeof path, 0);
    name = strrchr(path, '\\'); name = name ? name + 1 : path;
    get(base, &d, sizeof d); get(base + d.e_lfanew, &h, sizeof h);
    if (modn < 512) { mods[modn].at = base; mods[modn].size = h.OptionalHeader.SizeOfImage; snprintf(mods[modn].name, 128, "%s", name); modn++; }
    SymLoadModuleEx(proc, file, path[0] ? path : NULL, NULL, base, h.OptionalHeader.SizeOfImage, NULL, 0);
    /* 「dll!@1e4e0」：按模块里的位置下，给自己编的、没导出的函数用 */
    for (k = 0; k < wants; k++) if (want[k].name[0] == '@' && !_stricmp(want[k].dll, name) && count < 4096) {
        DWORD r = strtoul(want[k].name + 1, NULL, 16);
        sets[count].at = base + r; get(base + r, &sets[count].was, 1); sets[count].which = k; snprintf(sets[count].dll, 64, "%s", name); put(base + r, 0xcc); count++;
    }
    if (!h.OptionalHeader.DataDirectory[0].VirtualAddress) return;
    get(base + h.OptionalHeader.DataDirectory[0].VirtualAddress, &e, sizeof e);
    if (e.NumberOfNames > 200000) return;
    names = malloc(e.NumberOfNames * 4 + 4); ord = malloc(e.NumberOfNames * 2 + 2); fun = malloc(e.NumberOfFunctions * 4 + 4);
    get(base + e.AddressOfNames, names, e.NumberOfNames * 4); get(base + e.AddressOfNameOrdinals, ord, e.NumberOfNames * 2); get(base + e.AddressOfFunctions, fun, e.NumberOfFunctions * 4);
    for (i = 0; i < e.NumberOfNames; i++) {
        char fn[96]; int any = 0; for (k = 0; k < wants; k++) if (!want[k].dll[0] || !_stricmp(want[k].dll, name)) any = 1;
        if (!any) break;
        get(base + names[i], fn, 95); fn[95] = 0;
        for (k = 0; k < wants; k++) if ((!want[k].dll[0] || !_stricmp(want[k].dll, name)) && !strcmp(fn, want[k].name) && count < 4096 && ord[i] < e.NumberOfFunctions) {
            DWORD r = fun[ord[i]]; int j, dup = 0; if (r >= h.OptionalHeader.DataDirectory[0].VirtualAddress && r < h.OptionalHeader.DataDirectory[0].VirtualAddress + h.OptionalHeader.DataDirectory[0].Size) continue;
            for (j = 0; j < count; j++) dup |= sets[j].at == base + r;
            if (dup) continue;
            sets[count].at = base + r; get(base + r, &sets[count].was, 1); sets[count].which = k; snprintf(sets[count].dll, 64, "%s", name); put(base + r, 0xcc); count++;
        }
    }
    free(names); free(ord); free(fun);
}
/* 一个模块的导入表（连晚装载的）里填着的地址，都写上断点 */
static void around(const char *module)
{
    int k, d, i; IMAGE_DOS_HEADER dos; IMAGE_NT_HEADERS64 h;
    for (k = 0; k < modn && _stricmp(mods[k].name, module); k++);
    if (k == modn) { printf("没有这个模块 %s\n", module); return; }
    lo = mods[k].at; hi = lo + mods[k].size; get(lo, &dos, sizeof dos); get(lo + dos.e_lfanew, &h, sizeof h);
    for (d = 0; d < 2; d++) {
        DWORD64 at = lo + h.OptionalHeader.DataDirectory[d ? 13 : 1].VirtualAddress; if (at == lo) continue;
        for (;; at += d ? 32 : 20) {
            DWORD e[8]; DWORD64 slot, to; get(at, e, d ? 32 : 20); if (!(d ? e[1] : e[3])) break;
            for (slot = lo + (d ? e[3] : e[4]); get(slot, &to, 8), to; slot += 8) {
                MEMORY_BASIC_INFORMATION m; if ((to >= lo && to < hi) || count >= 4096) continue;
                for (i = 0; i < count && sets[i].at != to; i++);
                if (i < count || !VirtualQueryEx(proc, (void *)to, &m, sizeof m) || !(m.Protect & 0xf0)) continue;
                sets[count].at = to; get(to, &sets[count].was, 1); sets[count].which = -2; put(to, 0xcc); count++;
            }
        }
    }
    printf("从这里起看 %s 往外叫的，断点一共 %d 个\n", module, count);
}
static void bytes(DWORD64 a, int n)
{
    unsigned char b[96]; SIZE_T got = 0; int i; if (a < 0x10000 || !ReadProcessMemory(proc, (void *)a, b, n, &got)) return;
    for (i = 0; i < n; i += 4) printf(" %x", *(DWORD *)(b + i));
}
static void text(DWORD64 a)   /* 参数像字就打印 */
{
    WCHAR w[80]; int i, n = 0; if (a < 0x10000) return; get(a, w, sizeof w - 2); w[79] = 0;
    for (i = 0; w[i] && i < 79; i++) { if (w[i] < 32 || (w[i] > 126 && w[i] < 0x4e00) || w[i] > 0x9fff) { n = 0; break; } n++; }
    if (n > 2) printf(" \"%ls\"", w);
    else { char s[80]; get(a, s, 79); s[79] = 0; for (i = 0; s[i]; i++) if (s[i] < 32 || s[i] > 126) return; if (i > 3) printf(" '%s'", s); }
}

static int quiet; /* 这么多秒没动静，就把每条线程停在哪打一遍 */
static void everyone(void)
{
    int i;
    printf("%d 秒没动静，各线程停在：\n", quiet);
    for (i = 0; i < threadn; i++)
    {
        CONTEXT c;
        if (SuspendThread(threads[i].h) == (DWORD)-1) continue;
        memset(&c, 0, sizeof c); c.ContextFlags = CONTEXT_FULL;
        if (GetThreadContext(threads[i].h, &c)) { printf("  线程 %lx\n", threads[i].id); stack(threads[i].h, &c, 24); }
        ResumeThread(threads[i].h);
    }
    printf("打完了\n");
}

int main(int argc, char **argv)
{
    int i = 1, begun = 0; char cmd[4096] = ""; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; DEBUG_EVENT ev; DWORD how;
    setvbuf(stdout, NULL, _IONBF, 0);
    for (; i + 1 < argc && argv[i][0] == '-' && strchr("bwit", argv[i][1]); i += 2) {
        char *s = argv[i + 1], *x; if (argv[i][1] == 'i') { whose = s; continue; } if (argv[i][1] == 't') { quiet = atoi(s); continue; } struct brk *b = &want[wants++]; b->left = 1 << 30;
        if ((x = strchr(s, '!'))) { snprintf(b->dll, 64, "%.*s", (int)(x - s), s); s = x + 1; }
        snprintf(b->name, 96, "%s", s); if ((x = strchr(b->name, '>'))) { b->deep = atoi(x + 1); b->stack = 1; *x = 0; } if ((x = strchr(b->name, '='))) { b->back = 1; *x = 0; } if ((x = strchr(b->name, '+'))) { b->stack = 1; *x = 0; } if ((x = strchr(b->name, ':'))) { b->left = atoi(x + 1); *x = 0; }
        if (argv[i][1] == 'w') arm = b->name;
    }
    for (; i < argc; i++) { if (cmd[0]) strcat(cmd, " "); strcat(cmd, "\""); strcat(cmd, argv[i]); strcat(cmd, "\""); }
    SymSetOptions(SYMOPT_UNDNAME | SYMOPT_DEFERRED_LOADS);
    if (!CreateProcessA(NULL, cmd, NULL, NULL, FALSE, DEBUG_ONLY_THIS_PROCESS, NULL, NULL, &si, &pi)) { printf("开不了 %lu\n", GetLastError()); return 1; }
    for (;;) {
        if (!WaitForDebugEvent(&ev, quiet ? quiet * 1000 : INFINITE)) { if (!quiet || GetLastError() != ERROR_SEM_TIMEOUT) return 1; everyone(); quiet = 0; continue; }
        how = DBG_CONTINUE;
        switch (ev.dwDebugEventCode) {
        case CREATE_PROCESS_DEBUG_EVENT:
            proc = ev.u.CreateProcessInfo.hProcess; SymInitialize(proc, NULL, FALSE); threads[threadn].id = ev.dwThreadId; threads[threadn++].h = ev.u.CreateProcessInfo.hThread;
            loaded((DWORD64)ev.u.CreateProcessInfo.lpBaseOfImage, ev.u.CreateProcessInfo.hFile); break;
        case CREATE_THREAD_DEBUG_EVENT: if (threadn < 1024) { threads[threadn].id = ev.dwThreadId; threads[threadn++].h = ev.u.CreateThread.hThread; } break;
        case LOAD_DLL_DEBUG_EVENT: loaded((DWORD64)ev.u.LoadDll.lpBaseOfDll, ev.u.LoadDll.hFile); CloseHandle(ev.u.LoadDll.hFile); break;
        case UNLOAD_DLL_DEBUG_EVENT: { DWORD64 b = (DWORD64)ev.u.UnloadDll.lpBaseOfDll; int k; for (k = 0; k < modn; k++) if (mods[k].at == b) { int j; for (j = 0; j < count; j++) if (sets[j].at >= b && sets[j].at < b + mods[k].size) sets[j].at = 0; mods[k] = mods[--modn]; break; } SymUnloadModule64(proc, b); break; }
        case OUTPUT_DEBUG_STRING_EVENT: { char b[1024]; WCHAR w[512]; if (ev.u.DebugString.fUnicode) { get((DWORD64)ev.u.DebugString.lpDebugStringData, w, sizeof w - 2); w[511] = 0; printf("[%lx] 话：%ls\n", ev.dwThreadId, w); } else { get((DWORD64)ev.u.DebugString.lpDebugStringData, b, sizeof b - 1); b[1023] = 0; printf("[%lx] 话：%s\n", ev.dwThreadId, b); } break; }
        case EXIT_PROCESS_DEBUG_EVENT: printf("退出 %08lx\n", ev.u.ExitProcess.dwExitCode); ContinueDebugEvent(ev.dwProcessId, ev.dwThreadId, DBG_CONTINUE); return 0;
        case EXCEPTION_DEBUG_EVENT: {
            EXCEPTION_RECORD *r = &ev.u.Exception.ExceptionRecord; HANDLE t = thread(ev.dwThreadId); CONTEXT c; int k, hit = -1; memset(&c, 0, sizeof c); c.ContextFlags = CONTEXT_FULL; GetThreadContext(t, &c);
            if (r->ExceptionCode == EXCEPTION_BREAKPOINT) {
                for (k = 0; k < count; k++) if (sets[k].at == (DWORD64)r->ExceptionAddress) hit = k;
                if (hit >= 0) {
                    static struct brk any = { "", "", 1 << 30, 0, 0, 0 }; struct brk *b = sets[hit].which < 0 ? &any : &want[sets[hit].which]; DWORD64 ret; int j;
                    if (sets[hit].which == -1) {
                        c.Rip = sets[hit].at;
                        for (j = 0; j < threadn; j++) if (threads[j].id == ev.dwThreadId) { if (threads[j].ret == sets[hit].at && threads[j].sp == c.Rsp) { int z; printf("[%lx] %s 答 %llx\n", ev.dwThreadId, threads[j].call, c.Rax); if (threads[j].from >= 0) for (z = 0; z < 12; z++) if (threads[j].arg[z] > 0x10000) { printf("      出 %d:", z); bytes(threads[j].arg[z], 72); printf("\n"); } threads[j].ret = 0; } threads[j].redo = hit + 1; }
                        put(sets[hit].at, sets[hit].was); c.EFlags |= 0x100; SetThreadContext(t, &c); break;
                    }
                    c.Rip = sets[hit].at; get(c.Rsp, &ret, 8);
                    if (sets[hit].which == -2) {
                        if (ret >= lo && ret < hi) {
                            const char *name = where(sets[hit].at); int z, dup = 0; printf("[%lx]   %.150s(%llx, %llx, %llx, %llx)", ev.dwThreadId, name, c.Rcx, c.Rdx, c.R8, c.R9); text(c.Rcx); text(c.Rdx); text(c.R8); printf(" 从 +%llx\n", ret - lo);
                            for (j = 0; j < threadn; j++) if (threads[j].id == ev.dwThreadId && !threads[j].ret) {
                                threads[j].ret = ret; threads[j].sp = c.Rsp + 8; threads[j].from = -2; snprintf(threads[j].call, 160, "  %.150s", name);
                                for (z = 0; z < count; z++) dup |= sets[z].at == ret;
                                if (!dup && count < 4096) { sets[count].at = ret; get(ret, &sets[count].was, 1); sets[count].which = -1; put(ret, 0xcc); count++; }
                            }
                        }
                        b = &any;
                    } else
                    if (sets[hit].which >= 0 && b->deep) {
                        for (j = 0; j < threadn; j++) if (threads[j].id == ev.dwThreadId) break;
                        if (j < threadn && !threads[j].high) threads[j].high = c.Rsp;
                        if (j == threadn || threads[j].high < c.Rsp + b->deep * 1024ull) goto step;
                        b->deep = 0; b->left = 1;
                    }
                    if (b->left-- > 0) { printf("[%lx] %s(%llx, %llx, %llx, %llx)", ev.dwThreadId, b->name, c.Rcx, c.Rdx, c.R8, c.R9); text(c.Rcx); text(c.Rdx); text(c.R8); printf(" 从 %s\n", where(ret)); if (b->stack) stack(t, &c, 40);
                        if (b->back) for (j = 0; j < threadn; j++) if (threads[j].id == ev.dwThreadId && !threads[j].ret) {
                            int z, dup = 0; threads[j].ret = ret; threads[j].sp = c.Rsp + 8; threads[j].from = sets[hit].which; snprintf(threads[j].call, 160, "%s", b->name); get(c.Rsp + 8, threads[j].arg, sizeof threads[j].arg);
                            threads[j].arg[0] = c.Rcx; threads[j].arg[1] = c.Rdx; threads[j].arg[2] = c.R8; threads[j].arg[3] = c.R9;
                            for (z = 0; z < 12; z++) if (threads[j].arg[z] > 0x10000) { printf("      进 %d %llx:", z, threads[j].arg[z]); bytes(threads[j].arg[z], 72); printf("\n"); } else printf("      进 %d %llx\n", z, threads[j].arg[z]);
                            for (z = 0; z < count; z++) dup |= sets[z].at == ret;
                            if (!dup && count < 4096) { sets[count].at = ret; get(ret, &sets[count].was, 1); sets[count].which = -1; put(ret, 0xcc); count++; }
                        } }
                step:
                    if (whose && arm == b->name) { arm = NULL; around(whose); }
                    put(sets[hit].at, sets[hit].was); c.EFlags |= 0x100; SetThreadContext(t, &c);
                    for (j = 0; j < threadn; j++) if (threads[j].id == ev.dwThreadId) threads[j].redo = hit + 1;
                    break;
                }
                if (!begun) { begun = 1; break; }
            }
            if (r->ExceptionCode == EXCEPTION_SINGLE_STEP) { int j, mine = 0; for (j = 0; j < threadn; j++) if (threads[j].id == ev.dwThreadId && threads[j].redo) { struct set *s = &sets[threads[j].redo - 1]; threads[j].redo = 0; mine = 1; if (s->at) put(s->at, 0xcc); } if (mine) break; { HANDLE t = OpenThread(THREAD_ALL_ACCESS, FALSE, ev.dwThreadId); CONTEXT c; c.ContextFlags = CONTEXT_CONTROL; if (GetThreadContext(t, &c) && (c.EFlags & 0x100)) { c.EFlags &= ~0x100; SetThreadContext(t, &c); } CloseHandle(t); } break; }
            how = DBG_EXCEPTION_NOT_HANDLED;
            if (r->ExceptionCode == 0x406d1388) break;   /* 起线程名 */
            printf("[%lx] 异常 %08lx 第 %d 回 在 %s 参数", ev.dwThreadId, r->ExceptionCode, ev.u.Exception.dwFirstChance ? 1 : 2, where((DWORD64)r->ExceptionAddress));
            for (k = 0; k < (int)r->NumberParameters && k < 6; k++) printf(" %llx", (DWORD64)r->ExceptionInformation[k]);
            printf("\n"); stack(t, &c, ev.u.Exception.dwFirstChance ? 14 : 60); break; }
        }
        ContinueDebugEvent(ev.dwProcessId, ev.dwThreadId, how);
    }
}
