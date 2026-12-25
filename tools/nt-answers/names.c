/* SPDX-License-Identifier: MIT
 * 库：-lntdll
 * 名字树，几个进程一起用：列别的进程往目录里建的东西；继承来的、复制来的句柄也占着名字；自己没开着目录、按整条路径在里头建；
 * 一样东西按名字开两次、和交过来的那个，是同一个。
 * 依据：文档「Object Names」「Object Directories」「Kernel object namespaces」「Handle Inheritance」「DuplicateHandle」「CreateMutexW」（最后一个句柄关了对象才没）、
 * 「WaitForMultipleObjects」「CompareObjectHandles」。没有公开文档的 Nt 函数参数次序参照 Wine 的 include/winternl.h（LGPL，只取接口）；怎么答以真 Windows 为准。
 *
 * 每一步是一句话：谁 做什么。P 是这个进程，C、D 是照自己的命令行开的子进程，经匿名管道听一句做一句。句柄放在一个字母的格子里，@ 是 \BaseNamedObjects\kn_no_<进程号>。
 * 一行一个答案「NO/<哪一组>_<第几步> <那句话> = <状态>」，不打句柄、进程号。 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>

typedef NTSTATUS NTS;
#define N(name, ...) extern NTS NTAPI name(__VA_ARGS__);
N(NtCreateDirectoryObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)
N(NtOpenDirectoryObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)
N(NtQueryDirectoryObject, HANDLE, void *, ULONG, BOOLEAN, BOOLEAN, ULONG *, ULONG *)
N(NtCreateSymbolicLinkObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, UNICODE_STRING *)
N(NtOpenSymbolicLinkObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)
N(NtCreateEvent, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, int, BOOLEAN)
N(NtOpenEvent, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)
N(NtCreateMutant, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, BOOLEAN)
N(NtOpenMutant, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)
N(NtReleaseMutant, HANDLE, LONG *)
N(NtCreateSemaphore, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, LONG, LONG)
N(NtOpenSemaphore, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)
N(NtCreateSection, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, LARGE_INTEGER *, ULONG, ULONG, HANDLE)
N(NtOpenSection, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)
N(NtCreateTimer, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, int)
N(NtOpenTimer, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)
N(NtCreateJobObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)
N(NtOpenJobObject, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)
N(NtCreateIoCompletion, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, ULONG)
N(NtOpenIoCompletion, HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *)
N(NtDuplicateObject, HANDLE, HANDLE, HANDLE, HANDLE *, ACCESS_MASK, ULONG, ULONG)
N(NtCompareObjects, HANDLE, HANDLE)
N(NtSetEvent, HANDLE, LONG *)
N(NtWaitForMultipleObjects, ULONG, const HANDLE *, int, BOOLEAN, LARGE_INTEGER *)

static HANDLE slot[26], file;
static char base[80];
/* 开着的子进程：C、D */
static struct { HANDLE process, to, from; } kid[26];

static OBJECT_ATTRIBUTES *named(const char *path, ULONG attributes)
{
    static WCHAR text[200];
    static UNICODE_STRING u;
    static OBJECT_ATTRIBUTES o;
    char whole[200];
    snprintf(whole, sizeof whole, "%s%s", *path == '@' ? base : "", *path == '@' ? path + 1 : path);
    u.Length = (USHORT)(2 * MultiByteToWideChar(CP_UTF8, 0, whole, -1, text, 200) - 2);
    u.MaximumLength = u.Length + 2;
    u.Buffer = text;
    memset(&o, 0, sizeof o);
    o.Length = sizeof o;
    o.ObjectName = &u;
    o.Attributes = attributes;
    return &o;
}
/* 建（`make`）、打开一个 `kind`。给的属性是文档「OBJECT_ATTRIBUTES」的 OBJ_CASE_INSENSITIVE 0x40、OBJ_OPENIF 0x80 */
static NTS put(int make, const char *kind, const char *path, ULONG attributes, HANDLE *h)
{
    OBJECT_ATTRIBUTES *o = named(path, attributes);
    LARGE_INTEGER size = { .QuadPart = 0x1000 };
#define IS(name) if (!strcmp(kind, name))
    IS("event") return make ? NtCreateEvent(h, 0x1f0003, o, 0, 0) : NtOpenEvent(h, 0x1f0003, o);
    IS("auto") return make ? NtCreateEvent(h, 0x1f0003, o, 1, 1) : NtOpenEvent(h, 0x1f0003, o);
    IS("mutant") return make ? NtCreateMutant(h, 0x1f0001, o, 0) : NtOpenMutant(h, 0x1f0001, o);
    IS("semaphore") return make ? NtCreateSemaphore(h, 0x1f0003, o, 1, 5) : NtOpenSemaphore(h, 0x1f0003, o);
    IS("section") return make ? NtCreateSection(h, 0xf001f, o, &size, PAGE_READWRITE, SEC_COMMIT, 0) : NtOpenSection(h, 0xf001f, o);
    IS("filed") return make ? NtCreateSection(h, 0xf001f, o, &size, PAGE_READWRITE, SEC_COMMIT, file) : NtOpenSection(h, 0xf001f, o);
    IS("timer") return make ? NtCreateTimer(h, 0x1f0003, o, 0) : NtOpenTimer(h, 0x1f0003, o);
    IS("job") return make ? NtCreateJobObject(h, 0x1f001f, o) : NtOpenJobObject(h, 0x1f001f, o);
    IS("port") return make ? NtCreateIoCompletion(h, 0x1f0003, o, 0) : NtOpenIoCompletion(h, 0x1f0003, o);
    IS("directory") return make ? NtCreateDirectoryObject(h, 0xf000f, o) : NtOpenDirectoryObject(h, 0xf000f, o);
    IS("link") {
        static WCHAR to[] = L"\\BaseNamedObjects";
        UNICODE_STRING u = { sizeof to - 2, sizeof to, to };
        return make ? NtCreateSymbolicLinkObject(h, 0xf0001, o, &u) : NtOpenSymbolicLinkObject(h, 0xf0001, o);
    }
    return (NTS)0xdeadbeef;
}
static int by_text(const void *a, const void *b) { return strcmp(*(char **)a, *(char **)b); }
/* 目录里有什么：「名字:种类」，照字排好（真的次序是散列出来的）。`single` 是一次只要一个 */
static void list(const char *path, int single, char *out)
{
    static ULONG64 buffer[0x800];
    char *items[100], *at = out;
    HANDLE d = 0;
    ULONG context = 0, need;
    int n = 0, i;
    NTS s = NtOpenDirectoryObject(&d, 1, named(path, 0x40));
    if (s) { sprintf(out, "%08lX", s); return; }
    do {
        UNICODE_STRING *u = (void *)buffer;
        s = NtQueryDirectoryObject(d, buffer, sizeof buffer, single, 0, &context, &need);
        if (s < 0 || s == (NTS)0x8000001A) break;
        for (; u->Buffer && n < 100; u += 2) {
            items[n] = malloc(200);
            snprintf(items[n++], 200, "%ls:%ls", u[0].Buffer, u[1].Buffer);
            if (single) break;
        }
    } while (n < 100 && (single || s == 0x105));
    NtClose(d);
    qsort(items, n, sizeof *items, by_text);
    at += sprintf(at, "%d个", n);
    for (i = 0; i < n; i++) { at += sprintf(at, " %s", items[i]); free(items[i]); }
}

static void run(char *command, char *out);
/* 开一个子进程，叫 `who`；标了能继承的格子它都有 */
static void spawn(char who, char *out)
{
    SECURITY_ATTRIBUTES sa = { sizeof sa, 0, TRUE };
    STARTUPINFOA si = { sizeof si };
    PROCESS_INFORMATION pi = { 0 };
    HANDLE in_read, in_write, out_read, out_write;
    char self[MAX_PATH], line[1024], *at = line;
    int i;
    CreatePipe(&in_read, &in_write, &sa, 0);
    CreatePipe(&out_read, &out_write, &sa, 0);
    SetHandleInformation(in_write, HANDLE_FLAG_INHERIT, 0);
    SetHandleInformation(out_read, HANDLE_FLAG_INHERIT, 0);
    GetModuleFileNameA(0, self, MAX_PATH);
    at += sprintf(at, "\"%s\" child %s %llx %llx", self, base, (ULONG64)in_read, (ULONG64)out_write);
    for (i = 0; i < 26; i++) {
        DWORD flags = 0;
        if (slot[i] && GetHandleInformation(slot[i], &flags) && flags & HANDLE_FLAG_INHERIT) at += sprintf(at, " %c%llx", 'a' + i, (ULONG64)slot[i]);
    }
    i = CreateProcessA(self, line, 0, 0, TRUE, 0, 0, 0, &si, &pi);
    CloseHandle(in_read); CloseHandle(out_write);
    CloseHandle(pi.hThread);
    kid[who - 'A'].process = pi.hProcess; kid[who - 'A'].to = in_write; kid[who - 'A'].from = out_read;
    sprintf(out, "ok=%d", i);
}
static void hear(HANDLE from, char *out, int most)
{
    DWORD got;
    int n = 0;
    while (n < most - 1 && ReadFile(from, out + n, 1, &got, 0) && got && out[n] != '\n') n++;
    out[n] = 0;
}
static void tell(HANDLE to, const char *text) { DWORD n; WriteFile(to, text, (DWORD)strlen(text), &n, 0); WriteFile(to, "\n", 1, &n, 0); }
static void over(char who)
{
    int k = who - 'A';
    if (WaitForSingleObject(kid[k].process, 10000)) TerminateProcess(kid[k].process, 1);
    WaitForSingleObject(kid[k].process, 10000);
    CloseHandle(kid[k].process); CloseHandle(kid[k].to); CloseHandle(kid[k].from);
    memset(&kid[k], 0, sizeof kid[k]);
}

/* 做一句话，答案写进 `out` */
static void run(char *command, char *out)
{
    char verb[20] = "", one[8] = "", kind[20] = "", path[100] = "";
    LARGE_INTEGER now = { .QuadPart = 0 };
    ULONG attributes = 0x40;
    int n = sscanf(command, "%19s %7s %19s %99s %lx", verb, one, kind, path, &attributes);
    HANDLE *a = &slot[(one[0] - 'a') & 31], *b = &slot[(kind[0] - 'a') & 31];
    NTS s = (NTS)0xdeadbeef;
    (void)n;
#define DO(name) if (!strcmp(verb, name))
    /* 格子里原来有的先关掉：不然答错一步，后面的都跟着错 */
    if (*a && (!strcmp(verb, "make") || !strcmp(verb, "open"))) { NtClose(*a); *a = 0; }
    DO("make") s = put(1, kind, path, attributes, a);
    DO("open") s = put(0, kind, path, attributes, a);
    DO("close") { s = NtClose(*a); *a = 0; }
    DO("inherit") { s = SetHandleInformation(*a, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) ? 0 : (NTS)GetLastError(); }
    DO("wait") s = NtWaitForSingleObject(*a, 0, &now);
    DO("set") s = NtSetEvent(*a, 0);
    DO("release") s = NtReleaseMutant(*a, 0);
    DO("same") s = NtCompareObjects(*a, *b);
    DO("both") { HANDLE two[2] = { *a, *b }; s = NtWaitForMultipleObjects(2, two, 0, 0, &now); }
    DO("list") { list(command + 5, 0, out); return; }
    DO("each") { list(command + 5, 1, out); return; }
    DO("adopt") { *a = (HANDLE)(ULONG_PTR)strtoull(kind, 0, 16); s = 0; }
    DO("where") { sprintf(out, "%llx", (ULONG64)*a); return; }
    DO("spawn") { spawn(one[0], out); return; }
    DO("kill") { TerminateProcess(kid[one[0] - 'A'].process, 1); over(one[0]); s = 0; }
    /* give、move <格子> <谁>：复制给它，放进它同名的格子；move 是连自己的一起关（DUPLICATE_CLOSE_SOURCE）。fetch、grab：从它那里拿 */
    if (!strcmp(verb, "give") || !strcmp(verb, "move")) {
        HANDLE there = 0;
        char line[60], back[60];
        int k = kind[0] - 'A';
        s = NtDuplicateObject(GetCurrentProcess(), *a, kid[k].process, &there, 0, 0, *verb == 'm' ? 3 : 2);
        if (*verb == 'm') *a = 0;
        snprintf(line, sizeof line, "adopt %c %llx", one[0], (ULONG64)there);
        if (!s) { tell(kid[k].to, line); hear(kid[k].from, back, sizeof back); }
    }
    if (!strcmp(verb, "fetch") || !strcmp(verb, "grab")) {
        char line[60], back[60];
        int k = kind[0] - 'A';
        snprintf(line, sizeof line, "where %c", one[0]);
        tell(kid[k].to, line); hear(kid[k].from, back, sizeof back);
        *a = 0;
        s = NtDuplicateObject(kid[k].process, (HANDLE)(ULONG_PTR)strtoull(back, 0, 16), GetCurrentProcess(), a, 0, 0, *verb == 'g' ? 3 : 2);
    }
    sprintf(out, "%08lX", s);
}

/* 一组：一行一句，「谁 做什么」。做完把开着的都收掉 */
static void play(const char *group, const char *const *steps)
{
    static char out[20000];
    char line[200];
    int i, k;
    for (i = 0; steps[i]; i++) {
        char who = steps[i][0];
        snprintf(line, sizeof line, "%s", steps[i] + 2);
        if (who == 'P') run(line, out);
        else {
            tell(kid[who - 'A'].to, line);
            if (!strcmp(line, "exit")) { over(who); strcpy(out, "over"); }
            else hear(kid[who - 'A'].from, out, sizeof out);
        }
        printf("NO/%s_%02d\t%s = %s\n", group, i, steps[i], out);
        fflush(stdout);
    }
    for (k = 0; k < 26; k++) {
        if (kid[k].process) { tell(kid[k].to, "exit"); over('A' + k); }
        if (slot[k]) CloseHandle(slot[k]);
        slot[k] = 0;
    }
}
#define PLAY(group, ...) do { static const char *const steps[] = { __VA_ARGS__, 0 }; play(group, steps); } while (0)
int main(int argc, char **argv)
{
    static char command[300], out[20000];
    char path[MAX_PATH + 40], folder[MAX_PATH];
    GetTempPathA(MAX_PATH, folder);
    snprintf(path, sizeof path, "%skn_no_%lx", folder, (unsigned long)GetCurrentProcessId());
    file = CreateFileA(path, GENERIC_READ | GENERIC_WRITE, 7, 0, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, 0);
    if (argc > 4 && !strcmp(argv[1], "child")) {
        HANDLE from = (HANDLE)(ULONG_PTR)strtoull(argv[3], 0, 16), to = (HANDLE)(ULONG_PTR)strtoull(argv[4], 0, 16);
        int i;
        snprintf(base, sizeof base, "%s", argv[2]);
        for (i = 5; i < argc; i++) slot[argv[i][0] - 'a'] = (HANDLE)(ULONG_PTR)strtoull(argv[i] + 1, 0, 16);
        for (;;) {
            hear(from, command, sizeof command);
            if (!*command || !strcmp(command, "exit")) return 0;
            run(command, out);
            tell(to, out);
        }
    }
    snprintf(base, sizeof base, "\\BaseNamedObjects\\kn_no_%lx", (unsigned long)GetCurrentProcessId());

    /* 目录只有一份：谁建的都列得到，各列一回；关了的、没了的进程的不列 */
    PLAY("list", "P make d directory @", "P make a event @\\p_event", "P make b auto @\\p_auto", "P make c mutant @\\p_mutant", "P make f semaphore @\\p_semaphore",
        "P make g section @\\p_section", "P make h directory @\\p_directory", "P make i link @\\p_link", "P spawn C", "C list @", "C each @", "C make a event @\\c_event",
        "C make b link @\\C_LINK", "C make c event @\\p_directory\\deep", "C list @", "P list @", "P each @", "P list @\\p_directory", "C list @\\p_directory",
        "C open d event @\\p_event", "C list @", "C make e event @\\P_EVENT 0", "C list @", "P list @", "P close a", "C list @", "C close d", "C list @", "P list @",
        "P spawn D", "D list @", "D list @\\p_directory", "C exit", "D list @", "P list @", "P list @\\p_directory", "P close h", "D list @", "D list @\\p_directory");
    PLAY("list_empty", "P make d directory @", "P spawn C", "C list @", "C each @", "C make a mutant @\\a", "P list @", "C close a", "P list @", "P close d", "C list @");
    /* 表里放不下的几种，别的进程也列得到 */
    PLAY("list_more", "P make d directory @", "P make a timer @\\timer", "P make b job @\\job", "P make c port @\\port", "P make e filed @\\filed", "P list @", "P spawn C", "C list @");

    /* 子进程继承 */
#define KIND(kind) PLAY("inherited_" kind, "P make e " kind " @x", "P inherit e", "P spawn C", "P close e", "P open f " kind " @x", "P close f", "P make g " kind " @x", \
        "C open h " kind " @x", "C same e h", "C close h", "P open f " kind " @x", "P close f", "C close e", "P open f " kind " @x", "P make g " kind " @x")
    KIND("event"); KIND("auto"); KIND("mutant"); KIND("semaphore"); KIND("section"); KIND("directory"); KIND("link"); KIND("timer"); KIND("job"); KIND("port"); KIND("filed");
#undef KIND
    PLAY("inherited_third", "P make e mutant @x", "P inherit e", "P spawn C", "P close e", "P spawn D", "D open a mutant @x", "D close a", "D make a mutant @x", "D make a mutant @x c0", "D close a",
        "C exit", "D open a mutant @x", "D make a mutant @x");
    PLAY("inherited_killed", "P make e event @x", "P inherit e", "P spawn C", "P close e", "P open f event @x", "P close f", "P kill C", "P open f event @x");
    /* 两边都开着，关一边还在 */
    PLAY("inherited_both", "P make e event @x", "P inherit e", "P spawn C", "C close e", "P open f event @x", "P close f", "C open g event @x", "P close e", "P open f event @x", "P close f", "C close g",
        "P open f event @x");

    /* 复制过去、拿过来 */
#define KIND(kind) PLAY("given_" kind, "P make e " kind " @x", "P spawn C", "P give e C", "P close e", "P open f " kind " @x", "P close f", "P make g " kind " @x", \
        "C open h " kind " @x", "C same e h", "C close h", "C close e", "P open f " kind " @x", "P make g " kind " @x")
    KIND("event"); KIND("auto"); KIND("mutant"); KIND("semaphore"); KIND("section");
#undef KIND
    PLAY("moved", "P make e event @x", "P spawn C", "P move e C", "P open f event @x", "P close f", "C close e", "P open f event @x");
    PLAY("fetched", "P spawn C", "C make e event @x", "P fetch e C", "C close e", "C open f event @x", "C close f", "P close e", "C open f event @x");
    PLAY("grabbed", "P spawn C", "C make e mutant @x", "P grab e C", "C open f mutant @x", "C close f", "P open f mutant @x", "P same e f", "P close f", "P close e", "C open f mutant @x");
    PLAY("grabbed_exit", "P spawn C", "C make e section @x", "P grab e C", "C exit", "P make f section @x", "P open f section @x", "P close f", "P close e", "P open f section @x");

    /* 没开着目录，按整条路径 */
#define KIND(kind) PLAY("path_" kind, "P make d directory @", "P spawn C", "C make a " kind " @\\it", "C open b " kind " @\\it", "C same a b", "C make c " kind " @\\it", \
        "C make c " kind " @\\it c0", "C same a c", "C make z directory @\\it", "C close a", "C close c", "C make c " kind " @\\it", "C close b", "C open b " kind " @\\it", "C make b " kind " @\\it")
    KIND("event"); KIND("mutant"); KIND("semaphore"); KIND("section"); KIND("link"); KIND("timer"); KIND("job"); KIND("port"); KIND("filed");
#undef KIND
    PLAY("path_other", "P make d directory @", "P spawn C", "C make a timer @\\it", "P open b timer @\\it", "P make b timer @\\it", "P make b event @\\it");
    /* 自己开过又关了，别的进程还开着；目录都关了，名字就没了，再建的同名目录里是空的 */
    PLAY("path_closed", "P make d directory @", "P spawn C", "C open d directory @", "C make a timer @\\it", "C close d", "C open b timer @\\it", "C make c timer @\\it", "P make a job @\\mine", "P close d",
        "P open b job @\\mine", "C open d timer @\\it", "C make e directory @", "C open d timer @\\it", "C make d timer @\\it", "C list @", "P open b job @\\mine", "P list @");
    PLAY("path_maker_closed", "P make d directory @", "P make a port @\\it", "P spawn C", "C open d directory @", "P close d", "P open b port @\\it", "P make c port @\\it", "C close d", "P open c port @\\it");
    PLAY("path_deep", "P make d directory @", "P make e directory @\\sub", "P spawn C", "C make a timer @\\sub\\it", "C open b timer @\\sub\\it", "C open c timer @\\SUB\\it", "C make c timer @\\sub\\it",
        "P close e", "C open c timer @\\sub\\it");

    /* 一样东西开两次：全都要的等不行，用哪个句柄放都一样 */
    PLAY("twice_mutant", "P make d directory @", "P make m mutant @\\m", "P spawn C", "C open a mutant @\\m", "C open b mutant @\\m", "C wait a", "C wait b", "C release b", "C release b", "C release a",
        "P wait m", "P release m", "C both a b");
    PLAY("twice_event", "P make d directory @", "P make m auto @\\m", "P spawn C", "C open a auto @\\m", "C open b auto @\\m", "C both a b", "C wait a", "C wait b", "C set b", "P wait m");
    PLAY("twice_given", "P make m mutant @x", "P spawn C", "P give m C", "C open b mutant @x", "C both m b", "C wait m", "C release b", "P wait m", "P release m");
    CloseHandle(file);
    printf("NO/done\tyes\n");
    return 0;
}
