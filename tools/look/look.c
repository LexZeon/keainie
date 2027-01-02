#define COBJMACROS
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

struct brk { char dll[64], name[96]; int left, stack, back, deep; int begin; /* 第几回走到这里就从这里起一步步走 */ char after[64]; /* 要等这个断点命中过，答完才起步 */ int seen; };
static const char *only; /* 只说这个模块叫的 */ static int code_at(DWORD64 a); static struct brk want[700]; static int wants;
struct set { DWORD64 at; unsigned char was; int which; char dll[64]; };   /* which：-1 等它回来，-2 是 -i 那一种 */
static struct set sets[8192]; static char *arm, *whose; static DWORD64 lo, hi; static int count;
static struct { DWORD64 at, size; char name[128]; } mods[512]; static int modn;
static struct { DWORD id; HANDLE h; int redo, from; DWORD64 ret, sp, high, arg[12]; char call[160]; } threads[4096]; static int threadn;
static HANDLE proc;
/* -s 步数：某个带 = 的断点答完以后，那条线程一步步走，走出那个模块就记一笔（COM 接口不走导入表，只能这样看），走够步数停。只看走到哪个模块，不看指令 */
static struct { int steps, left; DWORD id; DWORD64 lo, hi; } walk;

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
    for (k = 0; k < wants; k++) if (want[k].name[0] == '@' && !_stricmp(want[k].dll, name) && count < 8192) {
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
        for (k = 0; k < wants; k++) if ((!want[k].dll[0] || !_stricmp(want[k].dll, name)) && !strcmp(fn, want[k].name) && count < 8192 && ord[i] < e.NumberOfFunctions) {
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
/* -k 建函数,放号的参数,放地址的参数,用函数,号,长度[,从谁头一回起]：建函数给出一块缓冲，用函数拿号和长度来用它，把那一段原样打出来 */
static struct { char make[80], use[80], since[80]; int id, at, key, size, on; struct { DWORD id; DWORD64 at; } kept[64]; int n; } kept;
static void keep_buffer(const char *call, const DWORD64 *arg)
{
    DWORD id; DWORD64 at; int i; if (!*kept.make || !strstr(call, kept.make)) return;
    get(arg[kept.id], &id, 4); get(arg[kept.at], &at, 8); for (i = 0; i < kept.n; i++) if (kept.kept[i].id == id) break;
    if (i == 64) return; if (i == kept.n) kept.n++; kept.kept[i].id = id; kept.kept[i].at = at;
}
static void show_buffer(const char *call, const DWORD64 *arg)
{
    static DWORD b[2048]; int i, n; if (!*kept.make) return; if (*kept.since && strstr(call, kept.since)) kept.on = 1;
    if ((*kept.since && !kept.on) || !strstr(call, kept.use)) return; n = (int)min((DWORD)arg[kept.size], sizeof b);
    for (i = 0; i < kept.n; i++) if (kept.kept[i].id == (DWORD)arg[kept.key]) { get(kept.kept[i].at, b, n); printf("      段 %x %x:", kept.kept[i].id, n); for (i = 0; i < n / 4; i++) printf(" %x", b[i]); printf("\n"); return; }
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

/* 从接口叫过去的：对着头一个参数的虚表找是第几格；第 0 格（要接口）把要的接口号也打出来 */
static void which_slot(CONTEXT *c)
{
    DWORD64 table = 0, at[128]; GUID g; int k;
    get(c->Rcx, &table, 8); if (c->Rcx < 0x10000 || table < 0x10000) return;
    for (k = 0; k < 128; k += 32) get(table + k * 8, at + k, 32 * 8);
    for (k = 0; k < 128 && at[k] != c->Rip; k++) ;
    if (k == 128) return;
    printf(" 第 %d 格 表 %s", k, where(table));
    if (!k) get(c->Rdx, &g, sizeof g), printf(" 要 %08lx-%04x-%04x-%02x%02x-%02x%02x%02x%02x%02x%02x", g.Data1, g.Data2, g.Data3, g.Data4[0], g.Data4[1], g.Data4[2], g.Data4[3], g.Data4[4], g.Data4[5], g.Data4[6], g.Data4[7]);
}
static DWORD64 named[2]; static const char *begin_at = "context.48";
static int dull(const char *name) { static const char *no[] = { "ucrtbase", "ntdll", "kernelbase", "KERNELBASE", "kernel32", "KERNEL32", "vcruntime", "VCRUNTIME", "msvcp", "MSVCP" }; int i; for (i = 0; i < 10; i++) if (!strncmp(name, no[i], strlen(no[i]))) return 1; return 0; }
static int ready(const struct brk *b) { int i, any = !*b->after; for (i = 0; i < wants; i++) if (!strcmp(want[i].name, b->after)) any |= want[i].seen > 0; return any; }
static int code_at(DWORD64 a) { int m; for (m = 0; m < modn; m++) if (a >= mods[m].at && a < mods[m].at + mods[m].size) return 1; { MEMORY_BASIC_INFORMATION i; return !VirtualQueryEx(proc, (void *)a, &i, sizeof i) || (i.Protect & 0xf0); } }   /* 指着模块或能执行的页就不看 */
/* 显卡的上下文：真 Windows 会换它的虚表，建的时候和用的时候不是同一张。拿到引擎自己那一个，见到新表就把每一格挂上 */
static DWORD64 objects[16], tables[64]; static int objectn, tablen; static struct { DWORD64 res, at; } mapped[64]; static int mappedn;
static DWORD64 copies[64][134];
static void tables_again(void)   /* 新表挂上；老表里换过函数的格也补挂（真 Windows 会就地换） */
{
    int i, j, k, n, fresh; DWORD64 t, now[134]; unsigned char c;
    for (i = 0; i < objectn; i++) {
        t = 0; get(objects[i], &t, 8); if (t < 0x10000) continue; for (j = 0; j < tablen && tables[j] != t; j++) ; if (j == 64) continue; fresh = j == tablen;
        get(t, now, sizeof now); if (!fresh && !memcmp(now, copies[j], sizeof now)) continue;
        if (fresh) { tables[tablen++] = t; printf("新表 %d 第 %d 张 在 %s\n", i, tablen, where(t)); } else printf("表 %d 换了", j);
        for (k = 7; k < 134; k++) {
            DWORD64 f = now[k]; if (!fresh && f == copies[j][k]) continue; if (!fresh) printf(" %d", k);
            if (!code_at(f) || count >= 8000 || wants >= 690) { printf(" (%d 挂不上)", k); continue; } for (n = 0; n < count && sets[n].at != f; n++) ; if (n < count) { if (sets[n].which < 0 || want[sets[n].which].back != 7) printf(" (%d 和别的同一个 %d)", k, sets[n].which); continue; }
            for (n = 0; n < wants; n++) if (want[n].back == 7 && atoi(want[n].name + 8) == k) break;
            if (n == wants) { wants++; sprintf(want[n].name, "context.%d", k); want[n].left = 1 << 30; want[n].back = 7; }
            get(f, &c, 1); sets[count].at = f; sets[count].was = c; sets[count].which = n; put(f, 0xcc); count++;
        }
        if (!fresh) printf("\n"); memcpy(copies[j], now, sizeof now);
    }
}
static void more_of(const char *call, const DWORD64 *arg, int after)
{
    DWORD b[96]; int i, n; DWORD64 at = 0, p = 0;
    if (after && *call == '@' && (strtoull(call + 1, 0, 16) == named[0] || strtoull(call + 1, 0, 16) == named[1])) { get(arg[1], &p, 8); if (p > 0x10000 && objectn < 16) { for (i = 0; i < objectn; i++) if (objects[i] == p) return; objects[objectn++] = p; tables_again(); } return; }
    if (!after && !strcmp(call, "context.48")) at = arg[4], n = 64;
    if (after && !strcmp(call, "context.14")) { get(arg[5], &p, 8); for (i = 0; i < mappedn; i++) if (mapped[i].res == arg[1]) break; if (i == 64) return; if (i == mappedn) mappedn++; mapped[i].res = arg[1]; mapped[i].at = p; return; }
    if (!after && !strcmp(call, "context.15")) { for (i = 0; i < mappedn; i++) if (mapped[i].res == arg[1]) at = mapped[i].at; n = 96; }
    if (at) { memset(b, 0, sizeof b); get(at, b, n * 4); printf("      里头"); for (i = 0; i < n; i++) printf(" %x", b[i]); printf("\n"); }
}
int why_main(int argc, char **argv)
{
    int i = 1, begun = 0; char cmd[4096] = ""; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; DEBUG_EVENT ev; DWORD how;
    setvbuf(stdout, NULL, _IONBF, 0);
    for (; i + 1 < argc && argv[i][0] == '-' && strchr("bwitks", argv[i][1]); i += 2) {
        char *s = argv[i + 1], *x; if (argv[i][1] == 'k') { sscanf(s, "%79[^,],%d,%d,%79[^,],%d,%d,%79s", kept.make, &kept.id, &kept.at, kept.use, &kept.key, &kept.size, kept.since); continue; } if (argv[i][1] == 's') { walk.steps = atoi(s); continue; } if (argv[i][1] == 'i') { whose = s; continue; } if (argv[i][1] == 't') { quiet = atoi(s); continue; } struct brk *b = &want[wants++]; b->left = 1 << 30;
        if ((x = strchr(s, '!'))) { snprintf(b->dll, 64, "%.*s", (int)(x - s), s); s = x + 1; }
        snprintf(b->name, 96, "%s", s); if ((x = strchr(b->name, '~'))) { *x++ = 0; if (*x >= '0' && *x <= '9') { b->begin = atoi(x); b->left = 0; } else snprintf(b->after, 64, "%s", x); } if ((x = strchr(b->name, '>'))) { b->deep = atoi(x + 1); b->stack = 1; *x = 0; } if ((x = strchr(b->name, '='))) { b->back = 1; *x = 0; } if ((x = strchr(b->name, '+'))) { b->stack = 1; *x = 0; } if ((x = strchr(b->name, ':'))) { b->left = atoi(x + 1); *x = 0; }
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
            proc = ev.u.CreateProcessInfo.hProcess; SymInitialize(proc, NULL, FALSE); { int z; for (z = 0; z < 4; z++) threads[threadn].id = ev.dwThreadId, threads[threadn++].h = ev.u.CreateProcessInfo.hThread; }   /* 一条线程占四格：套着叫的也接得住 */
            loaded((DWORD64)ev.u.CreateProcessInfo.lpBaseOfImage, ev.u.CreateProcessInfo.hFile); break;
        case CREATE_THREAD_DEBUG_EVENT: if (threadn < 4090) { int z; for (z = 0; z < 4; z++) threads[threadn].id = ev.dwThreadId, threads[threadn++].h = ev.u.CreateThread.hThread; } break;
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
                        for (j = 0; j < threadn; j++) if (threads[j].id == ev.dwThreadId) { if (threads[j].ret == sets[hit].at && threads[j].sp == c.Rsp) { int z; if (threads[j].from != -3) printf("[%lx] %s 答 %llx\n", ev.dwThreadId, threads[j].call, c.Rax); keep_buffer(threads[j].call, threads[j].arg); more_of(threads[j].call, threads[j].arg, 1); if (threads[j].from >= 0) for (z = only ? 1 : 0; z < (only ? 7 : 12); z++) if (threads[j].arg[z] > 0x10000 && !code_at(threads[j].arg[z])) { printf("      出 %d:", z); bytes(threads[j].arg[z], 72); printf("\n"); }
                            if (walk.id == ev.dwThreadId && threads[j].from == -2) for (z = 0; z < 6; z++) if (threads[j].arg[z] > 0x10000) { printf("      出 %d:", z); bytes(threads[j].arg[z], 24); printf("\n"); }
                            if (walk.steps && !walk.id && threads[j].from >= 0 && (only ? !strcmp(threads[j].call, begin_at) : ready(&want[threads[j].from]))) { int m; for (m = 0; m < modn; m++) if (sets[hit].at >= mods[m].at && sets[hit].at < mods[m].at + mods[m].size && (!whose || strstr(mods[m].name, whose))) { walk.lo = mods[m].at; walk.hi = walk.lo + mods[m].size; walk.id = ev.dwThreadId; walk.left = walk.steps; printf("[%lx] 从这里起一步步走\n", ev.dwThreadId); } }
                            threads[j].ret = 0; } threads[j].redo = hit + 1; }
                        put(sets[hit].at, sets[hit].was); c.EFlags |= 0x100; SetThreadContext(t, &c); break;
                    }
                    c.Rip = sets[hit].at; get(c.Rsp, &ret, 8);
                    if (sets[hit].which == -2) {
                        if (ret >= lo && ret < hi) {
                            const char *name = where(sets[hit].at); int z, dup = 0; printf("[%lx]   %.150s(%llx, %llx, %llx, %llx)", ev.dwThreadId, name, c.Rcx, c.Rdx, c.R8, c.R9); text(c.Rcx); text(c.Rdx); text(c.R8); printf(" 从 +%llx\n", ret - lo);
                            for (j = 0; j < threadn; j++) if (threads[j].id == ev.dwThreadId && !threads[j].ret) {
                                threads[j].ret = ret; threads[j].sp = c.Rsp + 8; threads[j].from = -2; snprintf(threads[j].call, 160, "  %.150s", name);
                                for (z = 0; z < count; z++) dup |= sets[z].at == ret;
                                if (!dup && count < 8192) { sets[count].at = ret; get(ret, &sets[count].was, 1); sets[count].which = -1; put(ret, 0xcc); count++; }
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
                    { int m, ok = !only; for (m = 0; !ok && m < modn; m++) ok = strstr(mods[m].name, only) && ret >= mods[m].at && ret < mods[m].at + mods[m].size; if (!ok) goto step; }
                    b->seen++; tables_again();
                    if (b->begin && !--b->begin && walk.steps && !walk.id) for (j = 0; j < modn; j++) if (sets[hit].at >= mods[j].at && sets[hit].at < mods[j].at + mods[j].size) { walk.lo = mods[j].at; walk.hi = walk.lo + mods[j].size; walk.id = ev.dwThreadId; walk.left = walk.steps; printf("[%lx] 走到 %s，从这里起一步步走\n", ev.dwThreadId, b->name); }
                    if (b->left-- > 0) { printf("[%lx] %s(%llx, %llx, %llx, %llx)", ev.dwThreadId, b->name, c.Rcx, c.Rdx, c.R8, c.R9); text(c.Rcx); text(c.Rdx); text(c.R8); printf(" 从 %s\n", where(ret)); if (b->stack) stack(t, &c, 40);
                        if (b->back) for (j = 0; j < threadn; j++) if (threads[j].id == ev.dwThreadId && !threads[j].ret) {
                            int z, dup = 0; threads[j].ret = ret; threads[j].sp = c.Rsp + 8; threads[j].from = sets[hit].which; snprintf(threads[j].call, 160, "%s", b->name); get(c.Rsp + 8, threads[j].arg, sizeof threads[j].arg);
                            threads[j].arg[0] = c.Rcx; threads[j].arg[1] = c.Rdx; threads[j].arg[2] = c.R8; threads[j].arg[3] = c.R9;
                            show_buffer(b->name, threads[j].arg); more_of(b->name, threads[j].arg, 0);
                            for (z = only ? 1 : 0; z < (only ? 7 : 12); z++) if (threads[j].arg[z] > 0x10000) { if (code_at(threads[j].arg[z])) continue; printf("      进 %d %llx:", z, threads[j].arg[z]); bytes(threads[j].arg[z], only ? 48 : 72); printf("\n"); } else printf("      进 %d %llx\n", z, threads[j].arg[z]);
                            for (z = 0; z < count; z++) dup |= sets[z].at == ret;
                            if (!dup && count < 8192) { sets[count].at = ret; get(ret, &sets[count].was, 1); sets[count].which = -1; put(ret, 0xcc); count++; }
                            break;
                        } }
                step:
                    if (whose && !only && arm == b->name) { arm = NULL; around(whose); }
                    put(sets[hit].at, sets[hit].was); c.EFlags |= 0x100; SetThreadContext(t, &c);
                    for (j = 0; j < threadn; j++) if (threads[j].id == ev.dwThreadId) threads[j].redo = hit + 1;
                    break;
                }
                if (!begun) { begun = 1; break; }
            }
            if (r->ExceptionCode == EXCEPTION_SINGLE_STEP) { int j, mine = 0; for (j = 0; j < threadn; j++) if (threads[j].id == ev.dwThreadId && threads[j].redo) { struct set *s = &sets[threads[j].redo - 1]; threads[j].redo = 0; mine = 1; if (s->at) put(s->at, 0xcc); }
                if (walk.id == ev.dwThreadId && walk.left > 0) {
                    CONTEXT c; DWORD64 ret; int z, dup = 0; memset(&c, 0, sizeof c); c.ContextFlags = CONTEXT_FULL; GetThreadContext(t, &c);
                    for (j = 0; j < threadn; j++) if (threads[j].id == ev.dwThreadId) break;
                    if (c.Rip >= walk.lo && c.Rip < walk.hi) { walk.left--; c.EFlags |= 0x100; SetThreadContext(t, &c); break; }
                    get(c.Rsp, &ret, 8);
                    if (j == threadn || ret < walk.lo || ret >= walk.hi) { printf("[%lx] 走出去了，还剩 %d 步\n", ev.dwThreadId, walk.left); walk.left = 0; break; }
                    threads[j].ret = ret; threads[j].sp = c.Rsp + 8; threads[j].from = -2; snprintf(threads[j].call, 160, "  步 %.140s", where(c.Rip)); get(c.Rsp + 8, threads[j].arg, sizeof threads[j].arg);
                    threads[j].arg[0] = c.Rcx; threads[j].arg[1] = c.Rdx; threads[j].arg[2] = c.R8; threads[j].arg[3] = c.R9;
                    if (dull(where(c.Rip))) threads[j].from = -3; else { printf("[%lx] %s(%llx, %llx, %llx, %llx, %llx, %llx)", ev.dwThreadId, threads[j].call, c.Rcx, c.Rdx, c.R8, c.R9, threads[j].arg[4], threads[j].arg[5]); text(c.Rcx); text(c.Rdx); which_slot(&c); printf(" 从 +%llx\n", ret - walk.lo);
                    for (z = 1; z < 4; z++) if (threads[j].arg[z] > 0x10000) { printf("      进 %d:", z); bytes(threads[j].arg[z], 24); printf("\n"); } }
                    for (z = 0; z < count; z++) dup |= sets[z].at == ret;
                    if (!dup && count < 8192) { sets[count].at = ret; get(ret, &sets[count].was, 1); sets[count].which = -1; put(ret, 0xcc); count++; }
                    c.EFlags &= ~0x100; SetThreadContext(t, &c); break;
                }
                if (mine) break; { HANDLE t = OpenThread(THREAD_ALL_ACCESS, FALSE, ev.dwThreadId); CONTEXT c; c.ContextFlags = CONTEXT_CONTROL; if (GetThreadContext(t, &c) && (c.EFlags & 0x100)) { c.EFlags &= ~0x100; SetThreadContext(t, &c); } CloseHandle(t); } break; }
            how = DBG_EXCEPTION_NOT_HANDLED;
            if (r->ExceptionCode == 0x406d1388) break;   /* 起线程名 */
            printf("[%lx] 异常 %08lx 第 %d 回 在 %s 参数", ev.dwThreadId, r->ExceptionCode, ev.u.Exception.dwFirstChance ? 1 : 2, where((DWORD64)r->ExceptionAddress));
            for (k = 0; k < (int)r->NumberParameters && k < 6; k++) printf(" %llx", (DWORD64)r->ExceptionInformation[k]);
            printf("\n"); stack(t, &c, ev.u.Exception.dwFirstChance ? 14 : 60); break; }
        }
        ContinueDebugEvent(ev.dwProcessId, ev.dwThreadId, how);
    }
}

#undef main
#include <initguid.h>
#include <d3d11.h>
#include <d2d1_1.h>
#include <roapi.h>
#include <winstring.h>
typedef HRESULT (WINAPI *Create)( IUnknown *, REFIID, void ** );
static char *line[1500]; static int lines;
static void at( const char *n, void *f, const char *how )
{
    HMODULE m = 0; char p[MAX_PATH], *b, *s = malloc( 200 ); if (!f || lines > 1300) return;
    GetModuleHandleExA( 6, f, &m ); if (!m) return; GetModuleFileNameA( m, p, MAX_PATH ); b = strrchr( p, '\\' ) + 1; sprintf( s, "%s!@%llx%s", b, (unsigned long long)((char *)f - (char *)m), how );
    { int i; for (i = 1; i < lines; i += 2) if (!strcmp( line[i], s )) { printf( "同 %s = %s\n", n, s ); return; } }
    printf( "标 %s = %s\n", n, s ); line[lines++] = "-b"; line[lines++] = s;
}
static void slots( const char *n, IUnknown *u, const GUID *g, int from, int to, const char *how )
{
    IUnknown *q = u; int k; char b[64]; if (g && (!u || FAILED(IUnknown_QueryInterface( u, g, (void **)&q )))) { printf( "没有 %s\n", n ); return; }
    for (k = from; k <= to; k++) { MEMORY_BASIC_INFORMATION i; void **v = *(void ***)q; if (!VirtualQuery( v + k, &i, sizeof i ) || i.State != MEM_COMMIT) break; sprintf( b, "%s.%d", n, k ); at( b, v[k], how ); }
}
#define G(n, ...) static const GUID n = __VA_ARGS__
G(desk, {0x5f4633fe,0x1e08,0x4cb8,{0x8c,0x75,0xce,0x24,0x33,0x3f,0x56,0x02}}); G(opener, {0xd14b6158,0xc3fa,0x4bce,{0x9c,0x1f,0xb6,0x1d,0x86,0x65,0xea,0xb0}}); G(beat, {0x6b556968,0x2d25,0x11e2,{0x99,0xf6,0x8b,0xc3,0x60,0x88,0x70,0x9b}});
G(vis, {0x2c4eef28,0x1bc0,0x4736,{0xb7,0xdd,0xb6,0x26,0x92,0xf9,0xbd,0x67}}); G(gpu1, {0xf13ebcd1,0x672c,0x4f8b,{0xa6,0x31,0x95,0x39,0xca,0x74,0x8d,0x71}}); G(gpu2, {0x26c5dc23,0xe49c,0x4b0a,{0x8f,0x79,0xe7,0xb1,0xac,0x80,0x4d,0x32}});
G(fac, {0x6f72c0a2,0x6db7,0x46e9,{0x9b,0x62,0xb5,0x8a,0x23,0xf4,0x92,0x8b}}); G(ctx, {0x2ea67ed7,0xd42e,0x4c07,{0x9d,0xd5,0xa9,0x1e,0xa2,0x3e,0x01,0xd2}}); G(factory1, {0xbb12d362,0xdaee,0x4b9a,{0xaa,0x1d,0x14,0xba,0x40,0x1c,0xfa,0x1f}}); G(dxgidev, {0x54ec77fa,0x1377,0x44e6,{0x8c,0x32,0x88,0xfd,0x5f,0x44,0xc8,0x4c}});
G(site, {0x8ca0442d,0xae80,0x47b0,{0xaf,0x23,0x81,0x3f,0xc1,0xda,0x9c,0xd0}}); G(act, {0x4c8421ca,0x3863,0x5236,{0xb0,0x9a,0x75,0x7c,0xf6,0x8c,0x5f,0xa5}});
static DWORD WINAPI dog( void *t ) { Sleep( (DWORD)(ULONG_PTR)t ); printf( "到点\n" ); if (proc) TerminateProcess( proc, 0 ); Sleep( 200 ); ExitProcess( 0 ); }
int main( int argc, char **argv )   /* look <秒> <程序> <参数…>：显卡、Direct2D、合成的每一格，dwmcorei 叫了什么、答什么 */
{
    ID3D11Device *g = 0; ID3D11DeviceContext *I = 0; ID2D1Factory1 *F = 0; ID2D1Device *D = 0; ID2D1DeviceContext *C = 0; IDXGIDevice *x = 0; IDXGIAdapter *A = 0; IDXGIFactory *Y = 0; IUnknown *d = 0;
    char *a[1600]; int i, n = 0; HMODULE m = LoadLibraryA( "dcomp.dll" ); setvbuf( stdout, NULL, _IONBF, 0 ); if (argc < 3) return 1; only = "dwmcorei";
    D3D11CreateDevice( 0, getenv( "LOOK_HW" ) ? D3D_DRIVER_TYPE_HARDWARE : D3D_DRIVER_TYPE_WARP, 0, D3D11_CREATE_DEVICE_BGRA_SUPPORT, 0, 0, D3D11_SDK_VERSION, &g, 0, &I ); D2D1CreateFactory( D2D1_FACTORY_TYPE_MULTI_THREADED, &factory1, NULL, (void **)&F );
    if (!g || !F) { printf( "没有显卡\n" ); return 1; }
    ID3D11Device_QueryInterface( g, &dxgidev, (void **)&x ); { void **v = *(void ***)g; HMODULE d = GetModuleHandleA( "d3d11.dll" ); named[0] = (char *)v[40] - (char *)d; named[1] = (char *)v[43] - (char *)d; } ID2D1Factory1_CreateDevice( F, x, &D ); if (D) ID2D1Device_CreateDeviceContext( D, 0, &C ); IDXGIDevice_GetAdapter( x, &A ); IDXGIAdapter_GetParent( A, &IID_IDXGIFactory, (void **)&Y );
    slots( "device", (IUnknown *)g, 0, 0, 0, "=" ); slots( "device", (IUnknown *)g, 0, 3, 49, "=" ); slots( "gpu1", (IUnknown *)g, &gpu1, 3, 5, "=" ); slots( "gpu2", (IUnknown *)g, &gpu2, 3, 10, "=" );
    slots( "dxgidev", (IUnknown *)x, 0, 7, 11, "=" ); slots( "adapter", (IUnknown *)A, 0, 6, 11, "=" ); slots( "factory", (IUnknown *)Y, 0, 7, 24, "=" );
    slots( "d2dfactory", (IUnknown *)F, 0, 3, 17, "=" ); slots( "morefactory", (IUnknown *)F, &fac, 3, 16, "=" ); slots( "d2ddevice", (IUnknown *)D, 0, 4, 8, "=" );
    slots( "d2d", (IUnknown *)C, 0, 0, 0, "=" ); slots( "d2d", (IUnknown *)C, 0, 4, 91, "=" ); slots( "more", (IUnknown *)C, &ctx, 3, 24, "=" );
    ((Create)GetProcAddress( m, "DCompositionCreateDevice2" ))( 0, &desk, (void **)&d ); if (d) { slots( "desk", d, &opener, 3, 47, "=" ); slots( "beat", d, &beat, 3, 12, "=" ); }
    { static char *more[] = { "d2d1.dll!D2D1InvertMatrix=", "d2d1.dll!D2D1IsMatrixInvertible=", "D3DCOMPILER_47.dll!D3DLoadModule", "D3DCOMPILER_47.dll!D3DCreateLinker" }; for (i = 0; i < 4; i++) { line[lines++] = "-b"; line[lines++] = more[i]; } }
    a[n++] = "why"; if (getenv( "LOOK_WALK" )) { a[n++] = "-s"; a[n++] = getenv( "LOOK_WALK" ); a[n++] = "-i"; a[n++] = "dwmcorei.dll"; if (getenv( "LOOK_FROM" )) begin_at = getenv( "LOOK_FROM" ); } for (i = 0; i < lines; i++) a[n++] = line[i]; for (i = 2; i < argc; i++) a[n++] = argv[i]; a[n] = 0;
    CreateThread( 0, 0, dog, (void *)(ULONG_PTR)(atoi( argv[1] ) * 1000), 0, 0 ); printf( "==== 开\n" ); return why_main( n, a );
}
