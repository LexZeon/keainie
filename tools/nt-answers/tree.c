/* SPDX-License-Identifier: MIT
 * 几层文件夹、五个符号链接、几个开着的文件夹句柄，照种子随机地照句柄（有时照整条路径）开、建、清空、删、改名、挪、建硬链接、问、列，
 * 每一步拿程序自己记的那棵树对：句柄说的是树上哪个文件夹，它后来叫什么、在哪都不影响。对不上就说是哪一步、停下。
 *   tree.exe [文件夹，写成 Z:\…\ 那样] [种子，默认 1] [走多少个五百步，默认 8] [nohard：盘上没有硬链接，不建]
 * 树记对了没有，拿真 Windows 验：那里也要一步都对得上。每行一个答案：Tree/<第几个五百步>\t对了几步、树上剩几样。
 * 名字分四种：a、b、c 只给文件夹，f、g、h 只给文件，L、M 是指着文件夹的链接，N、O、P 是指着文件的（真 Windows 的链接自己记着指的是不是文件夹，混着用就问成别的事了）。
 * 链接有就用现成的（底座上由 tree.links 先摆好），没有的自己建；它们会给改名、挪走，不删。库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>

#define NT(result, name, ...) typedef result(NTAPI *name##_t)(__VA_ARGS__); static name##_t p##name
NT(NTSTATUS, NtDeleteFile, OBJECT_ATTRIBUTES *);
NT(NTSTATUS, NtQueryAttributesFile, OBJECT_ATTRIBUTES *, void *);
NT(NTSTATUS, NtSetInformationFile, HANDLE, IO_STATUS_BLOCK *, void *, ULONG, int);
NT(NTSTATUS, NtQueryInformationFile, HANDLE, IO_STATUS_BLOCK *, void *, ULONG, int);
NT(NTSTATUS, NtQueryDirectoryFile, HANDLE, HANDLE, void *, void *, IO_STATUS_BLOCK *, void *, ULONG, int, BOOLEAN, UNICODE_STRING *, BOOLEAN);

#define ALL 4000
static int nohard;
#define DONT 0x1000 /* OBJ_DONT_REPARSE */
#define NO_NAME ((NTSTATUS)0xC0000034)
#define EXISTS ((NTSTATUS)0xC0000035)
#define NO_PATH ((NTSTATUS)0xC000003A)
#define DENIED ((NTSTATUS)0xC0000022)
#define TOO_MANY ((NTSTATUS)0xC0000280)
#define LINK_MET ((NTSTATUS)0xC000050B)

/* 记的树。0 是 tree_work，1 是它里面的 t，别的都在 t 里（有的链接指着 t 外面） */
enum { FOLDER, FILE_, LINK };
static struct { int used, kind, parent, token; char name; const char *to; } node[ALL];
static struct { HANDLE h; int node; } held[5];
static WCHAR here[300];
static int last_token;

static unsigned long long seed;
static unsigned rnd(unsigned n) { seed = seed * 6364136223846793005ull + 1442695040888963407ull; return (unsigned)(seed >> 40) % n; }

static int child(int folder, char name)
{
    int i;
    for (i = 1; i < ALL; i++) if (node[i].used && node[i].parent == folder && node[i].name == name) return i;
    return -1;
}

static int add(int folder, char name, int kind, int token)
{
    int i;
    for (i = 2; node[i].used; i++) {}
    node[i].used = 1, node[i].kind = kind, node[i].parent = folder, node[i].name = name, node[i].token = token, node[i].to = NULL;
    return i;
}

static int is_in(int which, int folder)
{
    for (; which > 0; which = node[which].parent) if (which == folder) return 1;
    return which == folder;
}

/* 照树走：答状态，在哪个文件夹里、叫什么、是哪个（没有的 -1，那时 folder 还说在哪） */
static struct found { int folder, node; char name; } found;
static NTSTATUS walk(int at, const char *path, int follow, int dont, int depth)
{
    if (depth > 40) return TOO_MANY;
    for (;;) {
        int last, next;
        char name;
        if (node[at].kind != FOLDER) return NO_PATH;
        if (path[0] == '.' && path[1] == '.') { at = node[at].parent; path += 3; continue; }
        name = path[0], last = !path[1], path += last ? 1 : 2;
        next = child(at, name);
        found.folder = at, found.node = next, found.name = name;
        if (next < 0) return last ? NO_NAME : NO_PATH;
        if (node[next].kind == LINK && (!last || follow)) {
            NTSTATUS s;
            if (dont) return LINK_MET;
            s = walk(at, node[next].to, 1, 0, depth + 1);
            if (s) return s == NO_NAME && !last ? NO_PATH : s;
            next = found.node;
        }
        if (last) return 0;
        at = next;
    }
}

/* 说一个文件：从哪个句柄起（-1 是整条路径，从 t 写起），一到三段 */
struct asked { int from; char path[8]; int dont; };
static struct asked ask(const char *ends)
{
    static const char middles[] = "abcabcLMabc";
    struct asked a;
    int i, n = rnd(3), at = 0;
    a.from = (int)rnd(6) - 1;
    if (a.from >= 0 && !held[a.from].h) a.from = 0;
    a.dont = !rnd(6);
    for (i = 0; i < n; i++) { a.path[at++] = middles[rnd(sizeof middles - 1)]; a.path[at++] = '\\'; }
    a.path[at++] = ends[rnd(strlen(ends))];
    a.path[at] = 0;
    return a;
}

static OBJECT_ATTRIBUTES *of(const struct asked *a)
{
    static OBJECT_ATTRIBUTES o;
    static UNICODE_STRING u;
    static WCHAR name[400];
    if (a->from < 0) wsprintfW(name, L"\\??\\%s\\t\\%hs", here, a->path); else wsprintfW(name, L"%hs", a->path);
    RtlInitUnicodeString(&u, name);
    InitializeObjectAttributes(&o, &u, OBJ_CASE_INSENSITIVE | (a->dont ? DONT : 0), a->from < 0 ? NULL : held[a->from].h, NULL);
    return &o;
}

static NTSTATUS where(const struct asked *a, int follow) { return walk(a->from < 0 ? 1 : held[a->from].node, a->path, follow, a->dont, 0); }

static NTSTATUS create(HANDLE *h, const struct asked *a, ULONG access, ULONG disposition, ULONG options)
{
    IO_STATUS_BLOCK io;
    *h = NULL;
    return NtCreateFile(h, access | SYNCHRONIZE, of(a), &io, NULL, 0x80, 7, disposition, options | FILE_SYNCHRONOUS_IO_NONALERT, NULL, 0);
}

static int token_in(HANDLE h)
{
    char text[20] = {0};
    DWORD n;
    SetFilePointer(h, 0, NULL, FILE_BEGIN);
    ReadFile(h, text, 19, &n, NULL);
    return atoi(text);
}

/* 句柄说的文件夹里有哪些，和树上的比；文件夹就靠这个认是不是它 */
static NTSTATUS same_list(HANDLE h, int folder)
{
    static char buffer[8192] __attribute__((aligned(8)));
    struct names { ULONG next, index, length; WCHAR name[1]; } *at = (void *)buffer;
    IO_STATUS_BLOCK io;
    int count = 0, i;
    NTSTATUS s = pNtQueryDirectoryFile(h, NULL, NULL, NULL, &io, buffer, sizeof buffer, 12, FALSE, NULL, TRUE);
    if (s) return s;
    for (;; at = (void *)((char *)at + at->next)) {
        if (at->name[0] != '.') { count++; if (at->length != 2 || child(folder, (char)at->name[0]) < 0) return 1; }
        if (!at->next) break;
    }
    for (i = 1; i < ALL; i++) if (node[i].used && node[i].parent == folder && i != folder) count--;
    return count ? 2 : 0;
}

/* 句柄现在叫什么 */
static int same_name(HANDLE h, int which)
{
    struct { ULONG length; WCHAR name[600]; } got;
    char want[200] = "", more[200];
    IO_STATUS_BLOCK io;
    int n, i;
    for (; which > 0; which = node[which].parent) { sprintf(more, "\\%c%s", node[which].name, want); strcpy(want, more); }
    if (pNtQueryInformationFile(h, &io, &got, sizeof got, 9)) return 0;
    n = strlen(want);
    if ((int)got.length / 2 < n) return 0;
    for (i = 0; i < n; i++) if (got.name[got.length / 2 - n + i] != (WCHAR)want[i]) return 0;
    return 1;
}

static char said[300];
static void say(const char *what, const struct asked *a, const struct asked *b)
{
    sprintf(said, "%s 从 %d 起 %s%s", what, a->from, a->path, a->dont ? " 不许经过链接" : "");
    if (b) sprintf(said + strlen(said), "，到 %d 起 %s", b->from, b->path);
}

static void show(int which)
{
    char path[200] = "", more[200];
    for (; which > 1; which = node[which].parent) { sprintf(more, "%c%s", node[which].name, path); strcpy(path, more); }
    printf(" %s", *path ? path : ".");
}

static int depth_of(int which) { int n = 0; for (; which > 0; which = node[which].parent) n++; return n; }

/* 一步。答对不对；这一步没法问的答 2 */
static int step(NTSTATUS *got, NTSTATUS *want)
{
    static const char folders[] = "abcabcLM", files[] = "fghfghNOP", any[] = "abcfghLMNOP";
    int op = rnd(20), slot = 1 + rnd(4), i, there, folder;
    struct asked a, b;
    char text[20], name;
    DWORD n;
    HANDLE h;
    *got = *want = 0;
    if (op < 3) { /* 换一个句柄 */
        a = ask(folders);
        say("开文件夹", &a, NULL);
        *want = where(&a, 1), there = found.node;
        /* 经链接的不说只要文件夹：那头没有时，真 Windows 照链接自己记的种类答，Mac 的链接不记种类 */
        *got = create(&h, &a, GENERIC_READ | FILE_TRAVERSE | FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY, FILE_OPEN, strpbrk(a.path + strlen(a.path) - 1, "LM") ? 0 : FILE_DIRECTORY_FILE);
        if (*got != *want) return 0;
        if (*got) return 1;
        if (held[slot].h) CloseHandle(held[slot].h);
        held[slot].h = h, held[slot].node = there;
        return same_name(h, there) && !(*got = same_list(h, there));
    }
    if (op == 3) {
        sprintf(said, "关 %d", slot);
        if (held[slot].h) CloseHandle(held[slot].h);
        held[slot].h = NULL;
        return 1;
    }
    if (op == 4) {
        sprintf(said, "列、问名字 %d", slot);
        return !held[slot].h || (same_name(held[slot].h, held[slot].node) && !(*got = same_list(held[slot].h, held[slot].node)));
    }
    if (op < 7) { /* 读一个文件 */
        a = ask(files);
        say("读", &a, NULL);
        *want = where(&a, 1), there = found.node;
        *got = create(&h, &a, GENERIC_READ, FILE_OPEN, 0);
        if (*got != *want) return 0;
        if (*got) return 1;
        i = token_in(h);
        CloseHandle(h);
        return i == node[there].token;
    }
    if (op < 10) { /* 建文件，有了的答有了，或者清空 */
        int over = !rnd(3);
        a = ask(files);
        say(over ? "清空或者新建" : "新建", &a, NULL);
        *want = where(&a, 1), folder = found.folder, name = found.name, there = found.node;
        if (*want == NO_NAME) *want = 0; else if (!*want && !over) *want = EXISTS;
        *got = create(&h, &a, GENERIC_READ | GENERIC_WRITE, over ? FILE_OVERWRITE_IF : FILE_CREATE, FILE_NON_DIRECTORY_FILE);
        if (*got != *want) return 0;
        if (*got) return 1;
        i = there < 0 ? ++last_token : node[there].token;
        if (there < 0) add(folder, name, FILE_, i); else if (token_in(h)) return 0;
        SetFilePointer(h, 0, NULL, FILE_BEGIN);
        sprintf(text, "%d", i);
        WriteFile(h, text, strlen(text), &n, NULL);
        CloseHandle(h);
        return 1;
    }
    if (op < 13) { /* 建文件夹 */
        a = ask("abc"); /* 经那头还没有的链接建文件夹，也看链接记的种类 */
        say("建文件夹", &a, NULL);
        *want = where(&a, 1), folder = found.folder, name = found.name;
        if (*want == NO_NAME && depth_of(folder) > 5) return 2;
        *want = *want == NO_NAME ? 0 : *want ? *want : EXISTS;
        *got = create(&h, &a, GENERIC_READ, FILE_CREATE, FILE_DIRECTORY_FILE);
        if (*got != *want) return 0;
        if (*got) return 1;
        CloseHandle(h);
        add(folder, name, FOLDER, 0);
        return 1;
    }
    if (op < 15) { /* 删：是链接的删那头的，有东西的文件夹答 0、不动 */
        a = ask(any);
        say("删", &a, NULL);
        *want = where(&a, 1), there = found.node;
        if (*want == TOO_MANY) *want = NO_NAME;
        for (i = 0; !*want && i < 5; i++) if (held[i].h && held[i].node == there) return 2; /* 还开着的，关了才没：另一回事 */
        *got = pNtDeleteFile(of(&a));
        if (*got != *want) return 0;
        for (i = 1; !*want && i < ALL; i++) if (node[i].used && node[i].parent == there && node[there].kind == FOLDER) return 1;
        if (!*want) node[there].used = 0;
        return 1;
    }
    if (op < 16) { /* 问：最后一段是链接的问它自己 */
        struct { LARGE_INTEGER times[4]; ULONG attributes, more; } about;
        a = ask(any);
        say("问属性", &a, NULL);
        *want = where(&a, 0), there = found.node;
        *got = pNtQueryAttributesFile(of(&a), &about);
        if (*got != *want || *got) return *got == *want;
        if (!!(about.attributes & 0x400) != (node[there].kind == LINK)) return 0;
        return node[there].kind == LINK || !!(about.attributes & 0x10) == (node[there].kind == FOLDER);
    }
    { /* 改名、挪；建硬链接 */
        struct { ULONG flags; HANDLE root; ULONG length; WCHAR name[400]; } to;
        IO_STATUS_BLOCK io;
        int hard = !rnd(4) && !nohard, over = !rnd(2), kind;
        a = ask(any);
        a.dont = 0;
        kind = strchr("abc", a.path[strlen(a.path) - 1]) ? FOLDER : strchr("fgh", a.path[strlen(a.path) - 1]) ? FILE_ : LINK;
        if (hard && kind != FILE_) return 2;
        b = ask(kind == FOLDER ? "abc" : kind == FILE_ ? "fgh" : strchr("LM", a.path[strlen(a.path) - 1]) ? "LM" : "NOP");
        b.dont = 0;
        say(hard ? (over ? "建硬链接、盖掉" : "建硬链接") : over ? "改名、盖掉" : "改名", &a, &b);
        *want = where(&a, 0), there = found.node;
        *got = create(&h, &a, DELETE | FILE_READ_ATTRIBUTES, FILE_OPEN, 0x200000);
        if (*got != *want) return 0;
        if (*got) return 1;
        *want = where(&b, 0), folder = found.folder, name = found.name, i = found.node;
        /* 盖掉链接的不问（底座上补不回来）；文件夹往自己里面挪的不问 */
        if (!*want && node[i].kind == LINK && i != there && over) { CloseHandle(h); return 2; }
        if ((!*want || *want == NO_NAME) && node[there].kind == FOLDER && is_in(folder, there)) { CloseHandle(h); return 2; }
        /* 到同一个文件的另一个硬链接名上，是另一套规矩（rename.c 问过） */
        if (!*want && i != there && kind == FILE_ && node[i].token == node[there].token) { CloseHandle(h); return 2; }
        if (*want == NO_NAME) *want = 0;
        else if (!*want && i != there) *want = over ? node[i].kind == FOLDER ? DENIED : 0 : EXISTS;
        else if (!*want && hard) *want = over ? 0 : EXISTS;
        /* 里面有开着的，文件夹改不了名；那里已经有了的、改成原来的名字的，也先答这个 */
        if ((!*want || *want == EXISTS) && !hard && node[there].kind == FOLDER)
            for (n = 0; n < 5; n++) if (held[n].h && held[n].node != there && is_in(held[n].node, there)) *want = DENIED;
        memset(&to, 0, sizeof to);
        to.flags = over;
        to.root = b.from < 0 ? NULL : held[b.from].h;
        if (b.from < 0) wsprintfW(to.name, L"\\??\\%s\\t\\%hs", here, b.path); else wsprintfW(to.name, L"%hs", b.path);
        to.length = lstrlenW(to.name) * 2;
        *got = pNtSetInformationFile(h, &io, &to, sizeof to, hard ? 11 : 10);
        CloseHandle(h);
        if (*got != *want) return 0;
        if (*got || i == there) return 1;
        if (i >= 0) node[i].used = 0;
        if (hard) add(folder, name, FILE_, node[there].token); else node[there].parent = folder, node[there].name = name;
        return 1;
    }
}

int main(int argc, char **argv)
{
    static const struct { char name; const char *to; WCHAR *text; DWORD folder; } links[] = {
        {'L', "a", L"a", 1}, {'M', "..\\b", L"..\\b", 1}, {'N', "f", L"f", 0}, {'O', "a\\g", L"a\\g", 0}, {'P', "L\\h", L"L\\h", 0}};
    HMODULE ntdll = GetModuleHandleA("ntdll");
    int first = 1, blocks = 8, i, block, done, all, r;
    WCHAR name[4] = L"t\\?";
    char folder[20] = "tree_work";
#define GET(name) p##name = (name##_t)(void *)GetProcAddress(ntdll, #name)
    GET(NtDeleteFile); GET(NtQueryAttributesFile); GET(NtSetInformationFile); GET(NtQueryInformationFile); GET(NtQueryDirectoryFile);
    if (argc > 1 && argv[1][1] == ':') { SetCurrentDirectoryA(argv[1]); argc--; argv++; }
    if (argc > 1) first = atoi(argv[1]);
    if (argc > 2) blocks = atoi(argv[2]);
    nohard = argc > 3 && !strcmp(argv[3], "nohard");
    if (first > 1) sprintf(folder, "tree_work%d", first); /* 真机上几个种子一起跑，各用各的 */
    CreateDirectoryA(folder, NULL);
    SetCurrentDirectoryA(folder);
    CreateDirectoryA("t", NULL);
    GetCurrentDirectoryW(300, here);
    node[0].used = node[1].used = 1, node[1].name = 't';
    for (i = 0; i < 5; i++) {
        name[2] = links[i].name;
        if (GetFileAttributesW(name) == INVALID_FILE_ATTRIBUTES) CreateSymbolicLinkW(name, links[i].text, links[i].folder | 2);
        node[add(1, links[i].name, LINK, 0)].to = links[i].to;
    }
    held[0].h = CreateFileA("t", GENERIC_READ | FILE_ADD_FILE | FILE_ADD_SUBDIRECTORY, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL);
    held[0].node = 1;
    seed = first * 0x9e3779b97f4a7c15ull;
    for (block = 0; block < blocks; block++) {
        for (done = 0; done < 500; done++) {
            NTSTATUS got, want;
            r = step(&got, &want);
            if (!r) {
                printf("Tree/%d\t第 %d 步不对：%s：答 %08lx，该是 %08lx。那时的句柄", block, done, said, (ULONG)got, (ULONG)want);
                for (i = 0; i < 5; i++) if (held[i].h) show(held[i].node);
                printf("，树");
                for (i = 2; i < ALL; i++) if (node[i].used) show(i);
                printf("\n");
                return 1;
            }
            if (r == 2) done--;
        }
        for (all = i = 0; i < ALL; i++) all += node[i].used;
        printf("Tree/%d\t%d %d\n", block, done, all);
        fflush(stdout);
    }
    return 0;
}
