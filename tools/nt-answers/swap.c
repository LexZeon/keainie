/* SPDX-License-Identifier: MIT
 * 拿着两个文件夹的句柄，照句柄在里面开、建、删、改名、建链接、问、列，另一边不停地把这两个文件夹的名字对换：
 * 句柄说的是哪个文件夹，不是它这时叫什么，所以一回都不该弄到另一个里去、一回都不该说没有。
 *   swap.exe [文件夹，写成 Z:\…\ 那样，默认在 swap_work\ 里] [每样几秒，默认 5]
 *   swap.exe 2 names（另在空目录问单段目标、整路径源；names-thread 只问线程，不起子进程）
 * 对换的先是同一个程序里的另一条线程，再是另一个程序。每行一个答案：Swap/<谁在换>/<做什么>\t错了几回，错了的后面跟头一回是什么样子。
 * x\l、y\l 是指着旁边 k 的符号链接，有就用现成的（底座上由 swap.links 先摆好），没有的自己建。库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

typedef NTSTATUS(NTAPI *delete_t)(OBJECT_ATTRIBUTES *);
typedef NTSTATUS(NTAPI *attributes_t)(OBJECT_ATTRIBUTES *, void *);
typedef NTSTATUS(NTAPI *set_t)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, int);
typedef NTSTATUS(NTAPI *list_t)(HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, void *, ULONG, int, BOOLEAN, UNICODE_STRING *, BOOLEAN);
static delete_t pNtDeleteFile;
static attributes_t pNtQueryAttributesFile;
static set_t pNtSetInformationFile;
static list_t pNtQueryDirectoryFile;

#define MISSING ((NTSTATUS)0xC0000034)
#define EXISTS ((NTSTATUS)0xC0000035)

enum { OPEN, DEEPER, LINK, MAKE, REMOVE, FOLDER, RENAME, ACROSS, HARD, ASK, LIST, SIMPLE, LINK_SIMPLE, FULL, KINDS };
static const char *const kinds[] = {"open", "open_deeper", "open_a_link", "create", "delete", "folder", "rename", "rename_across", "hard_link", "attributes", "list",
    "rename_simple", "link_simple", "full_open_rename_into_handle"};
static int more;
static long tried[KINDS];
static struct { long wrong; char first[160]; } bad[KINDS];
static volatile LONG stop, swaps;

static void check(int kind, int good, const char *what, NTSTATUS s, const char *text)
{
    if (good) return;
    if (!bad[kind].wrong++) sprintf(bad[kind].first, " (%s: %08lx %.40s)", what, (ULONG)s, text ? text : "");
}

static OBJECT_ATTRIBUTES *of(HANDLE root, const WCHAR *name)
{
    static OBJECT_ATTRIBUTES o;
    static UNICODE_STRING u;
    RtlInitUnicodeString(&u, name);
    InitializeObjectAttributes(&o, &u, OBJ_CASE_INSENSITIVE, root, NULL);
    return &o;
}

static NTSTATUS create(HANDLE *h, HANDLE root, const WCHAR *name, ULONG access, ULONG disposition, ULONG options)
{
    IO_STATUS_BLOCK io;
    *h = NULL;
    return NtCreateFile(h, access | SYNCHRONIZE, of(root, name), &io, NULL, 0x80, 7, disposition, options | FILE_SYNCHRONOUS_IO_NONALERT, NULL, 0);
}

/* 照句柄读一个文件 */
static NTSTATUS get(HANDLE root, const WCHAR *name, char *text)
{
    HANDLE h;
    DWORD n = 0;
    NTSTATUS s = create(&h, root, name, GENERIC_READ, FILE_OPEN, FILE_NON_DIRECTORY_FILE);
    text[0] = 0;
    if (s) return s;
    ReadFile(h, text, 30, &n, NULL);
    text[n] = 0;
    CloseHandle(h);
    return 0;
}

static NTSTATUS put(HANDLE root, const WCHAR *name, const char *text, HANDLE *keep)
{
    HANDLE h;
    DWORD n;
    NTSTATUS s = create(&h, root, name, GENERIC_WRITE | DELETE, FILE_CREATE, FILE_NON_DIRECTORY_FILE);
    if (s) return s;
    WriteFile(h, text, strlen(text), &n, NULL);
    if (keep) *keep = h; else CloseHandle(h);
    return 0;
}

/* 改名（10）、建硬链接（11），目标照句柄写 */
static NTSTATUS name_it(HANDLE h, HANDLE root, const WCHAR *name, int class)
{
    struct { BOOLEAN replace; HANDLE root; ULONG length; WCHAR name[40]; } to;
    IO_STATUS_BLOCK io;
    memset(&to, 0, sizeof to);
    to.root = root;
    to.length = lstrlenW(name) * 2;
    lstrcpyW(to.name, name);
    return pNtSetInformationFile(h, &io, &to, sizeof to, class);
}

static NTSTATUS dispose(HANDLE h)
{
    IO_STATUS_BLOCK io;
    BOOLEAN yes = TRUE;
    return pNtSetInformationFile(h, &io, &yes, 1, 13);
}

static NTSTATUS remove_it(HANDLE root, const WCHAR *name) { return pNtDeleteFile(of(root, name)); }

/* 列出来的名字排好、连起来 */
static NTSTATUS list(HANDLE h, char *all)
{
    static char buffer[4096] __attribute__((aligned(8)));
    IO_STATUS_BLOCK io;
    NTSTATUS s = pNtQueryDirectoryFile(h, NULL, NULL, NULL, &io, buffer, sizeof buffer, 12, FALSE, NULL, TRUE);
    struct names { ULONG next, index, length; WCHAR name[1]; } *at = (void *)buffer;
    char found[20][20];
    int n = 0, i, j;
    all[0] = 0;
    if (s) return s;
    for (;; at = (void *)((char *)at + at->next)) {
        if (n < 20 && at->name[0] != '.') { for (i = 0; i < 19 && i < (int)at->length / 2; i++) found[n][i] = (char)at->name[i]; found[n++][i] = 0; }
        if (!at->next) break;
    }
    for (i = 0; i < n; i++) for (j = i + 1; j < n; j++) if (strcmp(found[i], found[j]) > 0) { char t[20]; strcpy(t, found[i]); strcpy(found[i], found[j]); strcpy(found[j], t); }
    for (i = 0; i < n; i++) { strcat(all, found[i]); strcat(all, " "); }
    return 0;
}

/* 改到成为止：里面正有开着的文件时改不了 */
static int moved(const WCHAR *from, const WCHAR *to)
{
    int i;
    for (i = 0; i < 100000 && !stop; i++) if (MoveFileExW(from, to, 0)) return 1;
    return MoveFileExW(from, to, 0);
}

static DWORD WINAPI swapping(void *unused)
{
    while (!stop) {
        if (!moved(L"x", L"t")) break;
        moved(L"y", L"x");
        moved(L"t", L"y");
        swaps++;
    }
    return 0;
}

static void plain(const WCHAR *name, const char *text)
{
    DWORD n;
    HANDLE h = CreateFileW(name, GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(h, text, strlen(text), &n, NULL);
    CloseHandle(h);
}

static HANDLE folder(const WCHAR *name)
{
    return CreateFileW(name, GENERIC_READ | FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY | FILE_TRAVERSE, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
}

/* B141⑳：两个目录都有 tmp。只给新名字时，在源旁边改名或建链接；
 * 给了目标目录时，源按全路径开，读一字节才知道刚才开到哪个。改成的必须是那份。 */
static void names(HANDLE x, HANDLE y, int kind)
{
    HANDLE h = NULL, from = x, other = y, to;
    NTSTATUS s;
    char text[40], tag = 'X';
    DWORD n;
    s = put(x, L"tmp", "X", kind == FULL ? NULL : &h);
    if (!s) s = put(y, L"tmp", "Y", NULL);
    if (s) { check(kind, 0, "put", s, NULL); goto out; }
    if (kind == FULL) {
        h = CreateFileW(L"x\\tmp", GENERIC_READ | DELETE, 7, NULL, OPEN_EXISTING, 0, NULL);
        /* 对换的三步之间可以没有 x。没开到的不算尝试，另报开到几回。 */
        if (h == INVALID_HANDLE_VALUE) goto out;
        if (!ReadFile(h, &tag, 1, &n, NULL) || n != 1 || (tag != 'X' && tag != 'Y')) {
            check(kind, 0, "read", 0, NULL);
            goto out;
        }
        if (tag == 'Y') from = y, other = x;
    }
    tried[kind]++;
    to = kind == FULL ? other : from;
    s = name_it(h, kind == FULL ? to : NULL, L"doc", kind == LINK_SIMPLE ? 11 : 10);
    check(kind, !s, "set", s, NULL);
    s = get(to, L"doc", text);
    check(kind, !s && text[0] == tag && !text[1], "doc", s, text);
    s = get(to == x ? y : x, L"doc", text);
    check(kind, s == MISSING, "other doc", s, text);
    s = get(other, L"tmp", text);
    check(kind, !s && text[0] == (tag == 'X' ? 'Y' : 'X') && !text[1], "other tmp", s, text);
    s = get(from, L"tmp", text);
    check(kind, kind == LINK_SIMPLE ? !s && !strcmp(text, "X") : s == MISSING, "tmp", s, text);
out:
    if (h && h != INVALID_HANDLE_VALUE) CloseHandle(h);
    remove_it(x, L"doc"); remove_it(y, L"doc");
    remove_it(x, L"tmp"); remove_it(y, L"tmp");
}

static void work(HANDLE x, HANDLE y, DWORD ms)
{
    DWORD start = GetTickCount();
    char text[200];
    NTSTATUS s;
    HANDLE h;
    struct { LARGE_INTEGER times[4]; ULONG attributes; } about;
    while (GetTickCount() - start < ms) {
        if (more) {
            for (int i = SIMPLE; i < KINDS; i++) names(x, y, i);
            continue;
        }
        s = get(x, L"k", text), check(OPEN, !s && !strcmp(text, "X"), "x k", s, text);
        s = get(y, L"k", text), check(OPEN, !s && !strcmp(text, "Y"), "y k", s, text);
        s = get(x, L"only", text), check(OPEN, s == MISSING, "x only", s, text);
        s = get(x, L"s\\k", text), check(DEEPER, !s && !strcmp(text, "Xs"), "x s k", s, text);
        s = get(y, L"s\\k", text), check(DEEPER, !s && !strcmp(text, "Ys"), "y s k", s, text);
        /* 经链接的只说给人看（写到 stderr），不算答案：真 Windows 碰到链接换成整条路径从头再找，正对换着，几万回里会有几百回说没有、
         * 偶尔一回开到另一个文件夹里的 */
        s = get(x, L"l", text), check(LINK, !s && !strcmp(text, "X"), "x l", s, text);
        s = get(y, L"l", text), check(LINK, !s && !strcmp(text, "Y"), "y l", s, text);

        s = put(x, L"n", "Xn", NULL), check(MAKE, !s, "make", s, NULL);
        s = get(y, L"n", text), check(MAKE, s == MISSING, "in the other", s, text);
        s = put(x, L"k", "bad", NULL), check(MAKE, s == EXISTS, "again", s, NULL);
        s = get(x, L"n", text), check(MAKE, !s && !strcmp(text, "Xn"), "back", s, text);

        s = remove_it(x, L"only"), check(REMOVE, s == MISSING, "x only", s, NULL);
        s = get(y, L"only", text), check(REMOVE, !s && !strcmp(text, "V"), "the other is there", s, text);
        s = remove_it(x, L"n"), check(REMOVE, !s, "x n", s, NULL);
        s = get(x, L"n", text), check(REMOVE, s == MISSING, "gone", s, text);

        s = create(&h, x, L"d", GENERIC_READ, FILE_CREATE, FILE_DIRECTORY_FILE), check(FOLDER, !s, "make", s, NULL);
        if (!s) CloseHandle(h);
        s = pNtQueryAttributesFile(of(y, L"d"), &about), check(FOLDER, s == MISSING, "in the other", s, NULL);
        s = put(x, L"d\\in", "d", NULL), check(FOLDER, !s, "put in it", s, NULL);
        s = remove_it(x, L"d\\in"), check(FOLDER, !s, "take out", s, NULL);
        s = remove_it(x, L"d"), check(FOLDER, !s, "remove", s, NULL);

        s = put(x, L"r", "Xr", &h), check(RENAME, !s, "make", s, NULL);
        if (!s) {
            s = name_it(h, x, L"r2", 10), check(RENAME, !s, "in x", s, NULL);
            s = get(x, L"r", text), check(RENAME, s == MISSING, "the old name", s, text);
            s = get(x, L"r2", text), check(RENAME, !s && !strcmp(text, "Xr"), "the new name", s, text);
            s = get(y, L"r2", text), check(RENAME, s == MISSING, "in the other", s, text);
            s = name_it(h, y, L"r3", 10), check(ACROSS, !s, "to y", s, NULL);
            s = get(x, L"r3", text), check(ACROSS, s == MISSING, "still in x", s, text);
            s = get(y, L"r3", text), check(ACROSS, !s && !strcmp(text, "Xr"), "in y", s, text);
            s = name_it(h, x, L"r4", 11), check(HARD, !s, "to x", s, NULL);
            s = get(x, L"r4", text), check(HARD, !s && !strcmp(text, "Xr"), "in x", s, text);
            s = get(y, L"r4", text), check(HARD, s == MISSING, "in the other", s, text);
            s = remove_it(x, L"r4"), check(HARD, !s, "remove", s, NULL);
            s = dispose(h), check(ACROSS, !s, "dispose", s, NULL);
            CloseHandle(h);
            s = get(y, L"r3", text), check(ACROSS, s == MISSING, "disposed", s, text);
        }
        s = pNtQueryAttributesFile(of(x, L"only"), &about), check(ASK, s == MISSING, "x only", s, NULL);
        s = pNtQueryAttributesFile(of(y, L"only"), &about), check(ASK, !s, "y only", s, NULL);
        s = pNtQueryAttributesFile(of(x, L"s\\k"), &about), check(ASK, !s, "x s k", s, NULL);
        s = list(x, text), check(LIST, !s && !strcmp(text, "k l s "), "x", s, text);
        s = list(y, text), check(LIST, !s && !strcmp(text, "k l only s "), "y", s, text);
    }
}

static void answer(const char *who, long swapped)
{
    int i;
    if (more) for (i = SIMPLE; i < KINDS; i++) {
        check(i, tried[i] > 0, "no attempts", 0, NULL);
        fprintf(stderr, "%s %s 试了 %ld 回\n", who, kinds[i], tried[i]);
        tried[i] = 0;
    }
    for (i = more ? SIMPLE : 0; i < (more ? KINDS : SIMPLE); i++) fprintf(i == LINK ? stderr : stdout, "Swap/%s/%s\t%ld%s\n", who, kinds[i], bad[i].wrong, bad[i].first);
    printf("Swap/%s/swapped\t%d\n", who, swapped > 20);
    fprintf(stderr, "%s 对换了 %ld 回\n", who, swapped);
    memset(bad, 0, sizeof bad);
}

int main(int argc, char **argv)
{
    HMODULE ntdll = GetModuleHandleA("ntdll");
    DWORD seconds = 5;
    HANDLE x, y, t, map;
    WCHAR self[MAX_PATH], line[MAX_PATH + 20];
    STARTUPINFOW si = {sizeof si};
    PROCESS_INFORMATION pi;
    volatile LONG *shared;
    pNtDeleteFile = (delete_t)(void *)GetProcAddress(ntdll, "NtDeleteFile");
    pNtQueryAttributesFile = (attributes_t)(void *)GetProcAddress(ntdll, "NtQueryAttributesFile");
    pNtSetInformationFile = (set_t)(void *)GetProcAddress(ntdll, "NtSetInformationFile");
    pNtQueryDirectoryFile = (list_t)(void *)GetProcAddress(ntdll, "NtQueryDirectoryFile");
    /* 对换的那个程序 */
    if (argc > 1 && !strcmp(argv[1], "kid")) {
        map = OpenFileMappingA(FILE_MAP_WRITE, FALSE, "Local\\swap-counts");
        shared = MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 8);
        t = CreateThread(NULL, 0, swapping, NULL, 0, NULL);
        while (!shared[0]) { Sleep(5); shared[1] = swaps; }
        stop = 1;
        WaitForSingleObject(t, INFINITE);
        return 0;
    }
    if (argc > 1 && argv[1][1] == ':') { SetCurrentDirectoryA(argv[1]); argc--; argv++; }
    if (argc > 1) seconds = atoi(argv[1]);
    more = argc > 2 && (!strcmp(argv[2], "names") || !strcmp(argv[2], "names-thread"));
    if (more) {
        if (!CreateDirectoryA("swap_names_work", NULL) || !SetCurrentDirectoryA("swap_names_work")) return 2;
    } else {
        CreateDirectoryA("swap_work", NULL);
        SetCurrentDirectoryA("swap_work");
    }
    CreateDirectoryA("x", NULL); CreateDirectoryA("y", NULL); CreateDirectoryA("x\\s", NULL); CreateDirectoryA("y\\s", NULL);
    if (!more) {
        plain(L"x\\k", "X"); plain(L"y\\k", "Y"); plain(L"x\\s\\k", "Xs"); plain(L"y\\s\\k", "Ys"); plain(L"y\\only", "V");
        if (GetFileAttributesW(L"x\\l") == INVALID_FILE_ATTRIBUTES) CreateSymbolicLinkW(L"x\\l", L"k", 2);
        if (GetFileAttributesW(L"y\\l") == INVALID_FILE_ATTRIBUTES) CreateSymbolicLinkW(L"y\\l", L"k", 2);
    }
    x = folder(L"x"), y = folder(L"y");

    t = CreateThread(NULL, 0, swapping, NULL, 0, NULL);
    work(x, y, seconds * 1000);
    stop = 1;
    WaitForSingleObject(t, INFINITE);
    answer("a_thread", swaps);
    if (more && !strcmp(argv[2], "names-thread")) return 0;

    map = CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 8, "Local\\swap-counts");
    shared = MapViewOfFile(map, FILE_MAP_WRITE, 0, 0, 8);
    GetModuleFileNameW(NULL, self, MAX_PATH);
    wsprintfW(line, L"\"%s\" kid", self);
    if (CreateProcessW(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        work(x, y, seconds * 1000);
        shared[0] = 1;
        WaitForSingleObject(pi.hProcess, INFINITE);
    }
    answer("a_process", shared[1]);
    return 0;
}
