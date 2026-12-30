/* SPDX-License-Identifier: MIT
 * 标准答案探针（B109）：对 ntdll 的系统调用出一批题，每题打一行「调用/题目<TAB>答案」。
 * 同一份程序在真 Windows、Keainie Wine 和自己的底座上各跑一遍，逐行比对；真 Windows 的结果是标准答案。
 *
 * 出题的规矩：
 *   - 答案只写和地址、时间、机器无关的东西（状态码、取整后的大小、保护属性），同一个系统上每次都一样。
 *   - 原型和常量只取自微软公开文档（learn.microsoft.com 的 winternl、wdm、ntifs 页面），自己声明，不用 WDK 头文件。
 *   - 动到的文件只在临时文件夹，注册表只在 HKCU\Software\KeainieAnswers，跑完都删掉。 */
#include <windows.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stddef.h>
#ifdef _MSC_VER /* MSVC 没有 cpuid.h，用 intrin.h 的 __cpuid（文档「__cpuid, __cpuidex」） */
#include <intrin.h>
static unsigned cpuid_top(unsigned leaf) { int r[4]; __cpuid(r, (int)leaf); return (unsigned)r[0]; }
static void cpuid(unsigned leaf, unsigned *r) { __cpuid((int *)r, (int)leaf); }
#else
#include <cpuid.h>
static unsigned cpuid_top(unsigned leaf) { return __get_cpuid_max(leaf, NULL); }
static void cpuid(unsigned leaf, unsigned *r) { __get_cpuid(leaf, &r[0], &r[1], &r[2], &r[3]); }
#endif

typedef LONG NTS;
typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } USTR;
typedef struct { ULONG Length; HANDLE RootDirectory; USTR *ObjectName; ULONG Attributes; void *Sd, *Qos; } OATTR;
typedef struct { union { NTS Status; void *Pointer; } u; ULONG_PTR Information; } IOSB;

#define CUR ((HANDLE)(LONG_PTR)-1)
#define OBJ_CASE_INSENSITIVE 0x40
enum { FILE_SUPERSEDE_, FILE_OPEN_, FILE_CREATE_, FILE_OPEN_IF_, FILE_OVERWRITE_, FILE_OVERWRITE_IF_ };
#define FILE_SYNC 0x20     /* FILE_SYNCHRONOUS_IO_NONALERT */
#define FILE_DIRECTORY 0x1
#define FILE_NON_DIRECTORY 0x40

static NTS (NTAPI *pNtClose)(HANDLE);
static NTS (NTAPI *pNtAllocateVirtualMemory)(HANDLE, void **, ULONG_PTR, SIZE_T *, ULONG, ULONG);
static NTS (NTAPI *pNtFreeVirtualMemory)(HANDLE, void **, SIZE_T *, ULONG);
static NTS (NTAPI *pNtProtectVirtualMemory)(HANDLE, void **, SIZE_T *, ULONG, ULONG *);
static NTS (NTAPI *pNtQueryVirtualMemory)(HANDLE, void *, int, void *, SIZE_T, SIZE_T *);
static NTS (NTAPI *pNtCreateSection)(HANDLE *, ACCESS_MASK, OATTR *, LARGE_INTEGER *, ULONG, ULONG, HANDLE);
static NTS (NTAPI *pNtMapViewOfSection)(HANDLE, HANDLE, void **, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, int, ULONG, ULONG);
static NTS (NTAPI *pNtUnmapViewOfSection)(HANDLE, void *);
static NTS (NTAPI *pNtCreateFile)(HANDLE *, ACCESS_MASK, OATTR *, IOSB *, LARGE_INTEGER *, ULONG, ULONG, ULONG, ULONG, void *, ULONG);
static NTS (NTAPI *pNtOpenFile)(HANDLE *, ACCESS_MASK, OATTR *, IOSB *, ULONG, ULONG);
static NTS (NTAPI *pNtWriteFile)(HANDLE, HANDLE, void *, void *, IOSB *, const void *, ULONG, LARGE_INTEGER *, ULONG *);
static NTS (NTAPI *pNtQueryAttributesFile)(OATTR *, void *);
static NTS (NTAPI *pNtQueryVolumeInformationFile)(HANDLE, IOSB *, void *, ULONG, int);
static NTS (NTAPI *pNtCreateKey)(HANDLE *, ACCESS_MASK, OATTR *, ULONG, USTR *, ULONG, ULONG *);
static NTS (NTAPI *pNtOpenKey)(HANDLE *, ACCESS_MASK, OATTR *);
static NTS (NTAPI *pNtSetValueKey)(HANDLE, USTR *, ULONG, ULONG, const void *, ULONG);
static NTS (NTAPI *pNtQueryValueKey)(HANDLE, USTR *, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtDeleteKey)(HANDLE);
static NTS (NTAPI *pNtEnumerateKey)(HANDLE, ULONG, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtEnumerateValueKey)(HANDLE, ULONG, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtQueryKey)(HANDLE, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtQueryInformationProcess)(HANDLE, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtOpenProcess)(HANDLE *, ULONG, OATTR *, void *);
static NTS (NTAPI *pNtReadVirtualMemory)(HANDLE, const void *, void *, SIZE_T, SIZE_T *);
static NTS (NTAPI *pNtQueryInformationToken)(HANDLE, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtOpenProcessToken)(HANDLE, ACCESS_MASK, HANDLE *);
static NTS (NTAPI *pNtOpenProcessTokenEx)(HANDLE, ACCESS_MASK, ULONG, HANDLE *);
static NTS (NTAPI *pNtQuerySystemInformation)(int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtQuerySystemTime)(LARGE_INTEGER *);
static NTS (NTAPI *pNtQueryPerformanceCounter)(LARGE_INTEGER *, LARGE_INTEGER *);
static NTS (NTAPI *pNtQuerySection)(HANDLE, int, void *, SIZE_T, SIZE_T *);
static NTS (NTAPI *pNtOpenDirectoryObject)(HANDLE *, ACCESS_MASK, OATTR *);
static NTS (NTAPI *pNtOpenSection)(HANDLE *, ACCESS_MASK, OATTR *);
static NTS (NTAPI *pNtCreateEvent)(HANDLE *, ACCESS_MASK, OATTR *, int, BOOLEAN);
static NTS (NTAPI *pNtReadFile)(HANDLE, HANDLE, void *, void *, IOSB *, void *, ULONG, LARGE_INTEGER *, ULONG *);
static NTS (NTAPI *pNtQueryInformationFile)(HANDLE, IOSB *, void *, ULONG, ULONG);
static NTS (NTAPI *pNtQueryDirectoryFile)(HANDLE, HANDLE, void *, void *, IOSB *, void *, ULONG, ULONG, BOOLEAN, USTR *, BOOLEAN);
static NTS (NTAPI *pNtSetInformationFile)(HANDLE, IOSB *, void *, ULONG, ULONG);
static NTS (NTAPI *pNtWaitForSingleObject)(HANDLE, BOOLEAN, LARGE_INTEGER *);
static NTS (NTAPI *pNtDelayExecution)(BOOLEAN, LARGE_INTEGER *);
static NTS (NTAPI *pNtQueryObject)(HANDLE, ULONG, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtSetInformationObject)(HANDLE, ULONG, void *, ULONG);
static NTS (NTAPI *pNtOpenSymbolicLinkObject)(HANDLE *, ACCESS_MASK, OATTR *);
static NTS (NTAPI *pNtQuerySymbolicLinkObject)(HANDLE, USTR *, ULONG *);
static NTS (NTAPI *pNtCreateNamedPipeFile)(HANDLE *, ACCESS_MASK, OATTR *, IOSB *, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, LARGE_INTEGER *);
static NTS (NTAPI *pNtDuplicateObject)(HANDLE, HANDLE, HANDLE, HANDLE *, ACCESS_MASK, ULONG, ULONG);
static NTS (NTAPI *pNtOpenKeyEx)(HANDLE *, ACCESS_MASK, OATTR *, ULONG);
static NTS (NTAPI *pNtQueryInformationThread)(HANDLE, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtTerminateProcess)(HANDLE, NTS);
static NTS (NTAPI *pNtFsControlFile)(HANDLE, HANDLE, void *, void *, IOSB *, ULONG, const void *, ULONG, void *, ULONG);

static void st(const char *id, NTS s) { printf("%s\t%08lX\n", id, (unsigned long)s); }
#define SAY(id, ...) do { printf("%s\t", id); printf(__VA_ARGS__); printf("\n"); } while (0)
#define HEX(x) ((unsigned long long)(x))

#include "host.h"

static void ustr(USTR *u, const WCHAR *s) { u->Buffer = (WCHAR *)s; u->Length = (USHORT)(wcslen(s) * 2); u->MaximumLength = u->Length + 2; }
static void oattr(OATTR *o, HANDLE root, USTR *name)
{
    memset(o, 0, sizeof(*o));
    o->Length = sizeof(*o); o->RootDirectory = root; o->ObjectName = name; o->Attributes = OBJ_CASE_INSENSITIVE;
}

static HANDLE new_handle(void) { return CreateEventW(NULL, TRUE, FALSE, NULL); }
static void protect_handle(HANDLE h, int on) { SetHandleInformation(h, HANDLE_FLAG_PROTECT_FROM_CLOSE, on ? HANDLE_FLAG_PROTECT_FROM_CLOSE : 0); }
static int handle_is_open(HANDLE h) { DWORD flags; return GetHandleInformation(h, &flags) != 0; }
static int event_is_set(HANDLE h) { return WaitForSingleObject(h, 0) == WAIT_OBJECT_0; }
static HANDLE weaker_handle(HANDLE h, ULONG access) { HANDLE d = NULL; DuplicateHandle(GetCurrentProcess(), h, GetCurrentProcess(), &d, access, FALSE, 0); return d; }
#include "q_close.h"

#include "q_memory.h"

/* 一个要重定位的指针：指向自己，装到哪里就该指到哪里 */
static void *volatile anchor = (void *)&anchor;
static const char *where(ULONG_PTR v, const char *here, const char *first, ULONG_PTR file, SIZE_T size)
{
    if (v >= (ULONG_PTR)here && v < (ULONG_PTR)here + size) return "here";
    if (v >= (ULONG_PTR)first && v < (ULONG_PTR)first + size) return "first";
    return v >= file && v < file + size ? "file" : "other";
}

/* 把正在运行的这个 exe 再映射一份：原来的地址已经占着，第二份只能放到别处。看谁负责改重定位、文件头里的基址写什么 */
static void q_image(void)
{
    char *self = (char *)GetModuleHandleW(NULL), *p = NULL; WCHAR me[MAX_PATH]; HANDLE f, h = NULL; SIZE_T n = 0, size; NTS s; DWORD got;
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(self + ((IMAGE_DOS_HEADER *)self)->e_lfanew), *nt2;
    IMAGE_NT_HEADERS disk;

    size = (nt->OptionalHeader.SizeOfImage + 0xfff) & ~(SIZE_T)0xfff;
    SAY("NtMapViewOfSection/running_image", "header_base_here=%d pointer_here=%d", nt->OptionalHeader.ImageBase == (ULONG_PTR)self, anchor == (void *)&anchor);
    GetModuleFileNameW(NULL, me, MAX_PATH);
    f = CreateFileW(me, GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return;
    SetFilePointer(f, ((IMAGE_DOS_HEADER *)self)->e_lfanew, NULL, FILE_BEGIN);
    if (!ReadFile(f, &disk, sizeof(disk), &got, NULL) || got != sizeof(disk)) return;
    st("NtCreateSection/image", s = pNtCreateSection(&h, SECTION_MAP_READ | SECTION_MAP_EXECUTE | SECTION_QUERY, NULL, NULL, PAGE_EXECUTE_READ, SEC_IMAGE, f));
    CloseHandle(f);
    if (s) return;
    s = pNtMapViewOfSection(h, CUR, (void **)&p, 0, 0, NULL, &n, 1, 0, PAGE_READONLY);
    SAY("NtMapViewOfSection/image_second_view", "%08lX size_ok=%d align64k=%d", (unsigned long)s, n == size, !((ULONG_PTR)p & 0xffff));
    if (s >= 0 && p) {
        nt2 = (IMAGE_NT_HEADERS *)(p + ((IMAGE_DOS_HEADER *)p)->e_lfanew);
        SAY("NtMapViewOfSection/image_second_view_header", "base=%s", where(nt2->OptionalHeader.ImageBase, p, self, disk.OptionalHeader.ImageBase, size));
        SAY("NtMapViewOfSection/image_second_view_pointer", "points=%s", where(*(ULONG_PTR *)(p + ((char *)&anchor - self)), p, self, disk.OptionalHeader.ImageBase, size));
        pNtUnmapViewOfSection(CUR, p);
    }
    pNtClose(h);
}

static WCHAR dir[MAX_PATH * 2];
/* 写文件的题用的测试文件（见 host.h） */
static const WCHAR *test_file(void) { static WCHAR path[MAX_PATH * 3]; swprintf(path, MAX_PATH * 3, L"%ls\\w.txt", dir); return path; }
static void set_file(const char *text)
{
    DWORD n; HANDLE f = CreateFileW(test_file(), GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    WriteFile(f, text, (DWORD)strlen(text), &n, NULL); CloseHandle(f);
}
static HANDLE open_file(ULONG access, int keeps_position)
{
    WCHAR path[MAX_PATH * 3]; USTR u; OATTR o; IOSB io; HANDLE h = NULL;
    swprintf(path, MAX_PATH * 3, L"\\??\\%ls", test_file()); ustr(&u, path); oattr(&o, NULL, &u);
    pNtCreateFile(&h, access | SYNCHRONIZE, &o, &io, NULL, 0, 7, FILE_OPEN_, keeps_position ? FILE_SYNC : 0, NULL, 0);
    return h;
}
static const char *file_text(void)
{
    static char text[200]; DWORD n = 0, i; HANDLE f = CreateFileW(test_file(), GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    ReadFile(f, text, sizeof(text) - 1, &n, NULL); CloseHandle(f);
    for (i = 0; i < n; i++) if (!text[i]) text[i] = '.';
    text[n] = 0; return text;
}
static LONGLONG file_position(HANDLE h) { LARGE_INTEGER none = {0}, at; return SetFilePointerEx(h, none, &at, FILE_CURRENT) ? at.QuadPart : -1; }

static HANDLE reader;
static HANDLE open_pipe(void) { HANDLE w = NULL; CreatePipe(&reader, &w, NULL, 0); return w; }
static HANDLE pipe_reader(void) { return reader; }
static const char *pipe_text(void)
{
    static char text[64]; DWORD there = 0, n = 0;
    if (PeekNamedPipe(reader, NULL, 0, NULL, &there, NULL) && there) ReadFile(reader, text, sizeof(text) - 1, &n, NULL);
    text[n] = 0;
    return text;
}
static HANDLE open_console(void)
{
    HANDLE h = CreateConsoleScreenBuffer(GENERIC_READ | GENERIC_WRITE, 0, NULL, CONSOLE_TEXTMODE_BUFFER, NULL);
    if (h != INVALID_HANDLE_VALUE) return h;
    AllocConsole(); /* 没有控制台的地方自己开一个 */
    return CreateConsoleScreenBuffer(GENERIC_READ | GENERIC_WRITE, 0, NULL, CONSOLE_TEXTMODE_BUFFER, NULL);
}
static const char *console_text(HANDLE h)
{
    static char text[41]; COORD start = { 0, 0 }; DWORD n = 0;
    ReadConsoleOutputCharacterA(h, text, sizeof(text) - 1, start, &n);
    while (n && text[n - 1] == ' ') n--;
    text[n] = 0;
    return text;
}
static const char *half_readable(void)
{
    static char *end;
    if (!end) {
        char *p = VirtualAlloc(NULL, 0x2000, MEM_RESERVE, PAGE_READWRITE);
        VirtualAlloc(p, 0x1000, MEM_COMMIT, PAGE_READWRITE);
        end = p + 0x1000;
        memcpy(end - 4, "half", 4);
    }
    return end - 4;
}
#include "q_write.h"
#include "q_read.h"
/* 每次一个新文件，最后一起删 */
static unsigned images;
static const WCHAR *image_file(unsigned which) { static WCHAR path[MAX_PATH * 3]; swprintf(path, MAX_PATH * 3, L"%ls\\i%u.dll", dir, which); return path; }
static HANDLE new_image(const void *bytes, ULONG n, ULONG access)
{
    DWORD wrote; const WCHAR *path = image_file(images++); HANDLE f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_NEW, 0, NULL);
    WriteFile(f, bytes, n, &wrote, NULL); CloseHandle(f);
    return CreateFileW(path, access, 7, NULL, OPEN_EXISTING, 0, NULL);
}
static void delete_images(void) { while (images) DeleteFileW(image_file(--images)); }
#include "q_section.h"
#include "q_image.h"

/* 32 位的 exe 换地方时，真 Windows 只在最低的 16 MB 里随机挑一格，那里大多被进程自己的堆和栈占着，有的进程里试 60 次都放不成
 * （2026-12-12 实测）；标成 dll 的放在另一段宽敞的地址。所以 32 位的副本都标成 dll，问的规则不变 */
#define ROOMY (sizeof(void *) == 4 ? IMAGE_FILE_DLL : 0)

/* 映射一份没有正在运行的 exe（自己的副本）：第一次映射时谁改重定位；节的内容比 VirtualSize 长时，多出来的在不在内存里 */
static int image_copy(int turn) /* 返回 1：答完了；0：系统挑的地址已经有东西，要换一个新文件重来（32 位时常有） */
{
    char *self = (char *)GetModuleHandleW(NULL), *p = NULL; WCHAR me[MAX_PATH], path[MAX_PATH * 3]; HANDLE f, h = NULL; SIZE_T n = 0, size;
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(self + ((IMAGE_DOS_HEADER *)self)->e_lfanew), *nt2, disk;
    IMAGE_SECTION_HEADER *sec = IMAGE_FIRST_SECTION(nt); DWORD got, room, tail = 0; NTS s; int i, done = 1;

    size = (nt->OptionalHeader.SizeOfImage + 0xfff) & ~(SIZE_T)0xfff;
    GetModuleFileNameW(NULL, me, MAX_PATH);
    swprintf(path, MAX_PATH * 3, L"%ls\\copy%d.exe", dir, turn);
    if (!CopyFileW(me, path, TRUE)) return 1;
    f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) goto out;
    SetFilePointer(f, ((IMAGE_DOS_HEADER *)self)->e_lfanew, NULL, FILE_BEGIN);
    if (!ReadFile(f, &disk, sizeof(disk), &got, NULL) || got != sizeof(disk)) { CloseHandle(f); goto out; }
    disk.FileHeader.Characteristics |= ROOMY;
    SetFilePointer(f, ((IMAGE_DOS_HEADER *)self)->e_lfanew, NULL, FILE_BEGIN);
    WriteFile(f, &disk, sizeof(disk), &got, NULL);
    /* 找一节：文件里的内容比 VirtualSize 长，多出来的还在同一页。在多出来的地方写个记号 */
    for (i = 0; i < nt->FileHeader.NumberOfSections && !tail; i++) {
        room = 0x1000 - (sec[i].Misc.VirtualSize & 0xfff);
        if (sec[i].SizeOfRawData < sec[i].Misc.VirtualSize + 4 || room < 4 || room == 0x1000) continue;
        tail = sec[i].VirtualAddress + sec[i].Misc.VirtualSize;
        SetFilePointer(f, sec[i].PointerToRawData + sec[i].Misc.VirtualSize, NULL, FILE_BEGIN);
        WriteFile(f, "tail", 4, &got, NULL);
    }
    CloseHandle(f);
    f = CreateFileW(path, GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) goto out;
    s = pNtCreateSection(&h, SECTION_MAP_READ | SECTION_MAP_EXECUTE | SECTION_QUERY, NULL, NULL, PAGE_EXECUTE_READ, SEC_IMAGE, f);
    CloseHandle(f);
    if (s) goto out;
    s = pNtMapViewOfSection(h, CUR, (void **)&p, 0, 0, NULL, &n, 1, 0, PAGE_READONLY);
    if (s >= 0 && p) {
        nt2 = (IMAGE_NT_HEADERS *)(p + ((IMAGE_DOS_HEADER *)p)->e_lfanew);
        done = nt2->OptionalHeader.ImageBase == (ULONG_PTR)p || nt2->OptionalHeader.ImageBase == disk.OptionalHeader.ImageBase;
        if (!done) goto unmap;
        SAY("NtMapViewOfSection/image_first_view", "%08lX moved=%d", (unsigned long)s, (ULONG_PTR)p != disk.OptionalHeader.ImageBase);
        SAY("NtMapViewOfSection/image_first_view_header", "base=%s", where(nt2->OptionalHeader.ImageBase, p, self, disk.OptionalHeader.ImageBase, size));
        SAY("NtMapViewOfSection/image_first_view_pointer", "points=%s", where(*(ULONG_PTR *)(p + ((char *)&anchor - self)), p, self, disk.OptionalHeader.ImageBase, size));
        SAY("NtMapViewOfSection/image_tail_after_virtual_size", "found=%d kept=%d", tail != 0, tail && !memcmp(p + tail, "tail", 4));
unmap:
        pNtUnmapViewOfSection(CUR, p);
    }
    pNtClose(h);
out:
    DeleteFileW(path);
    return done;
}

static void q_image_copy(void)
{
    int turn;
    for (turn = 0; turn < 60 && !image_copy(turn); turn++) continue;
}

/* 程序启动时系统备好的几块内存在内存表里是什么样：线程数据块（TEB）、进程数据块（PEB）、启动参数、主线程的栈、ntdll.dll 的代码。
 * 底座要照着登记（ADR 0140）。只问种类、保护和相对位置，不问地址：每次运行不一样。
 * 字段照文档「TEB structure」「PEB structure」（winternl.h：TEB 的 Reserved1[12] 后面是 ProcessEnvironmentBlock；PEB 的 4 个字节、Reserved3[2]、Ldr
 * 后面是 ProcessParameters）自己算位置，和 winnt.h 的 NT_TIB（StackBase、StackLimit），
 * 栈的大小照文档「Thread Stack Size」：保留的是 exe 文件头的 SizeOfStackReserve。只在整卷里问：单题的 dll 不在主线程上。 */
static void start_region(const char *id, const void *at, MEMORY_BASIC_INFORMATION *m)
{
    SIZE_T got = 0;
    NTS s = pNtQueryVirtualMemory(CUR, (void *)at, 0, m, sizeof(*m), &got);
    if (s) { st(id, s); m->AllocationBase = NULL; return; }
    SAY(id, "aprot=%lx state=%lx prot=%lx type=%lx", (unsigned long)m->AllocationProtect, (unsigned long)m->State, (unsigned long)m->Protect, (unsigned long)m->Type);
}

/* PEB 里的处理器个数（ADR 0309）：Wine 的 cryptbase 照它算要多少随机数。文档「PEB structure」没写这一项，位置照 Wine 的 include/winternl.h
 * 当线索（64 位 0xb8、32 位 0x64），问真 Windows 那里是不是 GetSystemInfo 的处理器个数。只在整卷里问：单题的宿主给的 PEB 不是真的 */
static void q_peb_processors(void)
{
    SYSTEM_INFO si;
    const BYTE *peb = (const BYTE *)((void **)NtCurrentTeb())[12];
    GetSystemInfo(&si);
    SAY("Peb/processors", "match=%d", *(const ULONG *)(peb + (sizeof(void *) == 8 ? 0xb8 : 0x64)) == si.dwNumberOfProcessors);
}

static void q_start_memory(void)
{
    void **teb = (void **)NtCurrentTeb();
    NT_TIB *tib = (NT_TIB *)teb;
    char *peb = (char *)teb[12], *self = (char *)GetModuleHandleW(NULL);
    char *parameters = *(char **)(peb + sizeof(void *) + 3 * sizeof(void *));
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)((char *)self + ((IMAGE_DOS_HEADER *)self)->e_lfanew);
    MEMORY_BASIC_INFORMATION in_teb, in_peb, in_parameters, code, here, used, guard, bottom; SIZE_T got;
    volatile char anchor = 0;

    /* 在那块内存里的位置每次运行都不一样（第一次问时两遍对不上），只问它们之间的关系 */
    start_region("NtQueryVirtualMemory/start_teb", teb, &in_teb);
    start_region("NtQueryVirtualMemory/start_peb", peb, &in_peb);
    start_region("NtQueryVirtualMemory/start_parameters", parameters, &in_parameters);
    start_region("NtQueryVirtualMemory/start_ntdll_code", (const void *)pNtQueryVirtualMemory, &code);
    SAY("NtQueryVirtualMemory/start_teb_points_to_itself", "%d", tib->Self == tib);
    /* TEB 和 PEB 隔多远，同一台机器两次运行不一样：32 位（WOW64）一次 +3000、一次 -1FB000（运行 49069853523），
     * 64 位一次 +1000、一次 -1FF000（运行 49072260268）。只问在不在同一块里 */
    SAY("NtQueryVirtualMemory/start_peb_and_teb", "same_alloc=%d", in_teb.AllocationBase == in_peb.AllocationBase);
    SAY("NtQueryVirtualMemory/start_parameters_where", "same_alloc_as_peb=%d page_aligned=%d", in_parameters.AllocationBase == in_peb.AllocationBase,
        !((ULONG_PTR)parameters & 0xfff));

    /* 主线程的栈：查到的一段从查的那一页开始（文档「MEMORY_BASIC_INFORMATION」），所以另查 StackLimit 那一页 */
    if (pNtQueryVirtualMemory(CUR, (void *)&anchor, 0, &here, sizeof(here), &got)) return;
    if (pNtQueryVirtualMemory(CUR, tib->StackLimit, 0, &used, sizeof(used), &got)) return;
    SAY("NtQueryVirtualMemory/start_stack_here", "aprot=%lx state=%lx prot=%lx type=%lx top_is_stack_base=%d limit_to_base_one_region=%d", (unsigned long)here.AllocationProtect,
        (unsigned long)here.State, (unsigned long)here.Protect, (unsigned long)here.Type, (char *)here.BaseAddress + here.RegionSize == (char *)tib->StackBase,
        used.BaseAddress == tib->StackLimit && (char *)used.BaseAddress + used.RegionSize == (char *)tib->StackBase);
    if (pNtQueryVirtualMemory(CUR, (char *)tib->StackLimit - 0x1000, 0, &guard, sizeof(guard), &got)) return;
    SAY("NtQueryVirtualMemory/start_stack_guard", "aprot=%lx state=%lx prot=%lx type=%lx same_alloc=%d size=%llx", (unsigned long)guard.AllocationProtect,
        (unsigned long)guard.State, (unsigned long)guard.Protect, (unsigned long)guard.Type, guard.AllocationBase == here.AllocationBase, HEX(guard.RegionSize));
    if (pNtQueryVirtualMemory(CUR, here.AllocationBase, 0, &bottom, sizeof(bottom), &got)) return;
    /* 只问预留的是不是文件头写的，不把文件头里的数打出来：那是编译器的默认（gcc 2 MB，MSVC 1 MB），答案会跟着编译器变 */
    SAY("NtQueryVirtualMemory/start_stack_bottom", "state=%lx prot=%lx type=%lx reserve_is_header=%d",
        (unsigned long)bottom.State, (unsigned long)bottom.Protect, (unsigned long)bottom.Type,
        (ULONG_PTR)((char *)tib->StackBase - (char *)here.AllocationBase) == nt->OptionalHeader.SizeOfStackReserve);
}

/* 保护页（PAGE_GUARD）：文档「Creating Guard Pages」说程序碰一下就报 STATUS_GUARD_PAGE_VIOLATION（0x80000001），同时去掉保护，下次不再报。
 * 用文档「AddVectoredExceptionHandler」接住，记下报了几次、带的参数（文档「EXCEPTION_RECORD」），再接着执行（EXCEPTION_CONTINUE_EXECUTION）。
 * 还问系统调用替程序读写保护页时怎样，和主线程的栈往下长时怎样（文档「Thread Stack Size」：用到时才从预留的里提交）。
 * 只在整卷里问：要接异常，栈要在主线程上（ADR 0141）。 */
static volatile LONG guard_hits;
static volatile ULONG_PTR guard_kind, guard_at;
static volatile DWORD guard_params;
static LONG CALLBACK on_guard(EXCEPTION_POINTERS *e)
{
    EXCEPTION_RECORD *r = e->ExceptionRecord;
    if (r->ExceptionCode != 0x80000001) return EXCEPTION_CONTINUE_SEARCH;
    guard_hits++; guard_params = r->NumberParameters;
    guard_kind = r->NumberParameters > 0 ? r->ExceptionInformation[0] : 99;
    guard_at = r->NumberParameters > 1 ? r->ExceptionInformation[1] : 0;
    return EXCEPTION_CONTINUE_EXECUTION;
}
static ULONG prot_of(const void *at)
{
    MEMORY_BASIC_INFORMATION m; SIZE_T got = 0;
    return pNtQueryVirtualMemory(CUR, (void *)at, 0, &m, sizeof(m), &got) ? 0xffffffff : m.Protect;
}
/* 两页能读能写，第二页改成 protect 加保护 */
static char *guarded(ULONG protect)
{
    char *p = take(0x2000, MEM_RESERVE | MEM_COMMIT); void *at = p + 0x1000; SIZE_T n = 0x1000; ULONG old;
    pNtProtectVirtualMemory(CUR, &at, &n, protect | PAGE_GUARD, &old);
    guard_hits = 0; guard_kind = 0; guard_at = 0; guard_params = 0;
    return p;
}

static void q_guard(void)
{
    void *handler = AddVectoredExceptionHandler(1, on_guard);
    char *p, *g; volatile char *v; char c; LONG hits; IOSB io; HANDLE f; SIZE_T got; NTS s;
    NT_TIB *tib = (NT_TIB *)NtCurrentTeb();
    volatile char *limit; char *now; MEMORY_BASIC_INFORMATION used;
    int i;

    /* 读：报一次，保护去掉，再读不报 */
    p = guarded(PAGE_READWRITE); g = p + 0x1000; v = g;
    c = v[0x10]; hits = guard_hits; c += v[0x20];
    SAY("NtProtectVirtualMemory/guard_touch_read", "hits=%ld params=%lu kind=%llx at_ok=%d now=%lx again=%ld value=%d", hits, (unsigned long)guard_params,
        HEX(guard_kind), guard_at == (ULONG_PTR)(g + 0x10), prot_of(g), guard_hits - hits, c);
    give(p);
    /* 写：接着执行以后写进去了没有 */
    p = guarded(PAGE_READWRITE); g = p + 0x1000; v = g;
    v[0x10] = 7; hits = guard_hits; v[0x11] = 8;
    SAY("NtProtectVirtualMemory/guard_touch_write", "hits=%ld params=%lu kind=%llx at_ok=%d now=%lx again=%ld value=%d", hits, (unsigned long)guard_params,
        HEX(guard_kind), guard_at == (ULONG_PTR)(g + 0x10), prot_of(g), guard_hits - hits, v[0x10] + v[0x11]);
    give(p);
    /* 只读加保护：去掉以后还是只读 */
    p = guarded(PAGE_READONLY); g = p + 0x1000; v = g;
    c = v[0x10];
    SAY("NtProtectVirtualMemory/guard_touch_readonly", "hits=%ld kind=%llx now=%lx value=%d", (long)guard_hits, HEX(guard_kind), prot_of(g), c);
    give(p);
    /* 碰旁边那页不算 */
    p = guarded(PAGE_READWRITE); v = p;
    v[0xff0] = 1;
    SAY("NtProtectVirtualMemory/guard_touch_neighbour", "hits=%ld now=%lx", (long)guard_hits, prot_of(p + 0x1000));
    give(p);
    /* 系统调用从保护页里读：写文件 */
    p = guarded(PAGE_READWRITE); g = p + 0x1000;
    f = CreateFileW(test_file(), GENERIC_WRITE, 7, NULL, CREATE_ALWAYS, 0, NULL);
    memset(&io, 0x55, sizeof(io));
    s = pNtWriteFile(f, NULL, NULL, NULL, &io, g, 0x10, NULL, NULL);
    SAY("NtProtectVirtualMemory/guard_touch_by_write_file", "%08lX hits=%ld now=%lx", CODE(s), (long)guard_hits, prot_of(g));
    CloseHandle(f);
    give(p);
    /* 系统调用往保护页里写：查询的结果 */
    p = guarded(PAGE_READWRITE); g = p + 0x1000; got = 0;
    s = pNtQueryVirtualMemory(CUR, p, 0, g, sizeof(MEMORY_BASIC_INFORMATION), &got);
    SAY("NtProtectVirtualMemory/guard_touch_by_query", "%08lX hits=%ld now=%lx", CODE(s), (long)guard_hits, prot_of(g));
    give(p);

    /* 主线程的栈往下长：从保护页开始一页一页往下写 3 页 */
    guard_hits = 0;
    limit = tib->StackLimit;
    for (i = 1; i <= 3; i++) limit[-i * 0x1000] = 1;
    now = tib->StackLimit;
    if (!pNtQueryVirtualMemory(CUR, now, 0, &used, sizeof(used), &got))
        SAY("NtQueryVirtualMemory/start_stack_grow", "hits=%ld moved=%llx guard_below=%lx one_region=%d", (long)guard_hits, HEX((char *)limit - now),
            prot_of(now - 0x1000), (char *)used.BaseAddress + used.RegionSize == (char *)tib->StackBase);
    RemoveVectoredExceptionHandler(handler);
}

static const char *test_path(void)
{
    static char path[MAX_PATH * 4]; WCHAR nt[MAX_PATH * 3];
    swprintf(nt, MAX_PATH * 3, L"\\??\\%ls", test_file());
    WideCharToMultiByte(CP_UTF8, 0, nt, -1, path, sizeof(path), NULL, NULL);
    return path;
}
static LONGLONG file_time(void);
static HANDLE open_nul(void) { return CreateFileW(L"NUL", GENERIC_READ | GENERIC_WRITE, 3, NULL, OPEN_EXISTING, 0, NULL); }
#include "q_volume.h"
#include "q_attributes.h"
#include "q_create.h"
#include "q_open.h"
#include "q_fileinfo.h"
#include "q_lock.h"
#include "q_eof.h"
#include "q_shm.h"
#include "q_xproc.h"
#include "q_share.h"
#include "q_flush.h"
#include "q_capacity.h"
#include "q_dispose.h"
#include "q_basic.h"
#include "q_dispose2.h"
#include "q_hardlink.h"
#include "q_hardlink2.h"
#include "q_fastfail.h"
#include "q_timer_resolution.h"
#include "q_named.h"

static void q_file(void)
{
    q_create();
    q_volume();
    q_attributes();
    q_open();
}

#include "q_regenum.h"

static void q_registry(void)
{
    HKEY root; HANDLE k = NULL, k2; USTR u; OATTR o; ULONG disp = 0, need; NTS s; BYTE buf[256]; DWORD v = 0x12345678;

    if (RegOpenKeyExW(HKEY_CURRENT_USER, L"Software", 0, KEY_ALL_ACCESS, &root)) return;
    ustr(&u, L"KeainieAnswers"); oattr(&o, root, &u);
    st("NtOpenKey/missing", pNtOpenKey(&k, KEY_READ, &o));
    s = pNtCreateKey(&k, KEY_ALL_ACCESS, &o, 0, NULL, REG_OPTION_VOLATILE, &disp);
    SAY("NtCreateKey/new", "%08lX disposition=%lx", (unsigned long)s, disp);
    if (s) return;
    s = pNtCreateKey(&k2, KEY_ALL_ACCESS, &o, 0, NULL, REG_OPTION_VOLATILE, &disp);
    SAY("NtCreateKey/existing", "%08lX disposition=%lx", (unsigned long)s, disp);
    if (!s) pNtClose(k2);
    ustr(&u, L"keainieANSWERS"); st("NtOpenKey/other_case", s = pNtOpenKey(&k2, KEY_READ, &o)); if (!s) pNtClose(k2);
    ustr(&u, L"KeainieAnswers\\x\\y"); st("NtCreateKey/missing_parent", pNtCreateKey(&k2, KEY_ALL_ACCESS, &o, 0, NULL, REG_OPTION_VOLATILE, &disp));
    ustr(&u, L"\\KeainieAnswers"); st("NtOpenKey/leading_slash_with_root", pNtOpenKey(&k2, KEY_READ, &o));
    oattr(&o, NULL, &u); ustr(&u, L"KeainieAnswers"); st("NtOpenKey/relative_without_root", pNtOpenKey(&k2, KEY_READ, &o));

    ustr(&u, L"v"); st("NtQueryValueKey/missing", pNtQueryValueKey(k, &u, 2, buf, sizeof(buf), &need));
    st("NtSetValueKey/dword", pNtSetValueKey(k, &u, 0, REG_DWORD, &v, sizeof(v)));
    memset(buf, 0, sizeof(buf)); need = 0;
    s = pNtQueryValueKey(k, &u, 2, buf, sizeof(buf), &need); /* KeyValuePartialInformation：序号、类型、长度、数据 */
    SAY("NtQueryValueKey/partial", "%08lX need=%lx type=%lx len=%lx data=%lx", (unsigned long)s, need, ((ULONG *)buf)[1], ((ULONG *)buf)[2], ((ULONG *)buf)[3]);
    /* KeyValueBasicInformation：序号、类型、名字长度、名字（第一个字） */
    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtQueryValueKey(k, &u, 0, buf, sizeof(buf), &need);
    SAY("NtQueryValueKey/basic", "%08lX need=%lx type=%lx name_len=%lx name0=%x", (unsigned long)s, need, ((ULONG *)buf)[1], ((ULONG *)buf)[2], ((WCHAR *)(buf + 12))[0]);
    /* KeyValueFullInformation：序号、类型、数据在哪、数据长度、名字长度、名字，数据在后面；名字和数据之间的字节写不写 */
    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtQueryValueKey(k, &u, 1, buf, sizeof(buf), &need);
    { ULONG *f = (ULONG *)buf; SAY("NtQueryValueKey/full", "%08lX need=%lx type=%lx data_offset=%lx data_len=%lx name_len=%lx gap=%x data=%lx", (unsigned long)s, need, f[1], f[2], f[3], f[4], buf[22], f[2] < 252 ? *(ULONG *)(buf + f[2]) : 0UL); }
    need = 0; s = pNtQueryValueKey(k, &u, 1, buf, 20, &need);
    SAY("NtQueryValueKey/full_header_only", "%08lX need=%lx", (unsigned long)s, need);
    /* 数据对齐到几：名字 3 个字时，对齐到 4 在 28，对齐到 8 在 32 */
    { USTR n3; ustr(&n3, L"abc"); pNtSetValueKey(k, &n3, 0, REG_DWORD, &v, sizeof(v));
      memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtQueryValueKey(k, &n3, 1, buf, sizeof(buf), &need);
      SAY("NtQueryValueKey/full_name_of_3", "%08lX need=%lx data_offset=%lx", (unsigned long)s, need, ((ULONG *)buf)[2]); }
    need = 0; s = pNtQueryValueKey(k, &u, 2, buf, 12, &need);
    SAY("NtQueryValueKey/header_only", "%08lX need=%lx", (unsigned long)s, need);
    need = 0; s = pNtQueryValueKey(k, &u, 2, buf, 4, &need);
    SAY("NtQueryValueKey/too_small", "%08lX need=%lx", (unsigned long)s, need);
    st("NtQueryValueKey/bad_class", pNtQueryValueKey(k, &u, 99, buf, sizeof(buf), &need));
    st("NtSetValueKey/empty", pNtSetValueKey(k, &u, 0, REG_SZ, NULL, 0));
    need = 0; s = pNtQueryValueKey(k, &u, 2, buf, sizeof(buf), &need);
    SAY("NtQueryValueKey/empty", "%08lX need=%lx type=%lx len=%lx", (unsigned long)s, need, ((ULONG *)buf)[1], ((ULONG *)buf)[2]);
    q_registry_list(k);
    if (!pNtDeleteKey(k)) st("NtSetValueKey/deleted_key", pNtSetValueKey(k, &u, 0, REG_DWORD, &v, sizeof(v)));
    pNtClose(k);
    RegCloseKey(root);
}

/* 查进程、查系统、查时间的题（q_info.h）从旁边看一眼的东西 */
static void process_facts(ULONG_PTR *f)
{
    DWORD_PTR mine = 0, system = 0;
    f[0] = (ULONG_PTR)((void **)NtCurrentTeb())[12]; /* 文档「TEB structure」：Reserved1[12] 后面是 ProcessEnvironmentBlock */
    f[1] = GetCurrentProcessId();
    f[2] = GetProcessAffinityMask(GetCurrentProcess(), &mine, &system) ? mine : 0;
    /* 文档「Scheduling Priorities」：优先级类别配上 THREAD_PRIORITY_NORMAL 的基本优先级 */
    switch (GetPriorityClass(GetCurrentProcess())) {
    case IDLE_PRIORITY_CLASS: f[3] = 4; break;
    case BELOW_NORMAL_PRIORITY_CLASS: f[3] = 6; break;
    case NORMAL_PRIORITY_CLASS: f[3] = 8; break;
    case ABOVE_NORMAL_PRIORITY_CLASS: f[3] = 10; break;
    case HIGH_PRIORITY_CLASS: f[3] = 13; break;
    case REALTIME_PRIORITY_CLASS: f[3] = 24; break;
    default: f[3] = 0;
    }
}
static void system_facts(ULONG_PTR *f)
{
    SYSTEM_INFO si; MEMORYSTATUSEX m; DWORD adjustment = 0, increment = 0; BOOL disabled;
    GetSystemInfo(&si);
    if (!GetSystemTimeAdjustment(&adjustment, &increment, &disabled)) increment = 0;
    m.dwLength = sizeof(m);
    if (!GlobalMemoryStatusEx(&m)) m.ullTotalPhys = 0;
    f[0] = si.dwPageSize; f[1] = (ULONG_PTR)si.lpMinimumApplicationAddress; f[2] = (ULONG_PTR)si.lpMaximumApplicationAddress;
    f[3] = si.dwActiveProcessorMask; f[4] = si.dwNumberOfProcessors; f[5] = si.dwAllocationGranularity; f[6] = (ULONG_PTR)(m.ullTotalPhys / si.dwPageSize);
    f[7] = increment;
    /* 文档「SYSTEM_INFO structure」：架构、级别、修订号；再加上 CPUID 第 1 叶的 EAX（处理器签名），拿来看级别、修订号是怎么算的 */
    f[8] = si.wProcessorArchitecture; f[9] = si.wProcessorLevel; f[10] = si.wProcessorRevision;
    {
        unsigned r[4] = { 0 };
        cpuid(1, r); /* 文件开头的包装：gcc 和 MSVC 都编得过 */
        f[11] = r[0];
    }
}
static LONGLONG file_time(void) { FILETIME t; GetSystemTimeAsFileTime(&t); return (LONGLONG)t.dwHighDateTime << 32 | t.dwLowDateTime; }
static void wait_ms(ULONG ms) { Sleep(ms); }
#include "q_info.h"
/* 文档「GetTickCount」：开机以来的毫秒数，精度受系统时钟限制，一般 10～16 毫秒走一格；「GetTickCount64」一样，不回绕；
 * 「QueryInterruptTime」「QueryUnbiasedInterruptTime」：中断时间，100 纳秒为单位，每个时钟中断走一格。
 * 程序不进系统调用、直接读共享数据页里的这几格（借来的 kernelbase 也这样读），ADR 0231。用的是 kernel32，只有「整卷」有。
 * 每次转圈都有上限：一秒内看不到它走就算不走 */
static void (WINAPI *pQueryInterruptTime)(ULONGLONG *);
static void q_tick_count(void)
{
    DWORD a, b, start, step, low = 0xffffffff, high = 0; ULONGLONG t64, it = 0, unbiased = 0; LONGLONG diff;
    int i, n, moved = 0, same = 0; BOOL ok;
    HMODULE base = GetModuleHandleW(L"kernelbase.dll");

    /* 走不走：转到它变一下（最多一秒，看 QueryPerformanceCounter） */
    LARGE_INTEGER c0, c, f; QueryPerformanceFrequency(&f); QueryPerformanceCounter(&c0);
    a = GetTickCount();
    do { b = GetTickCount(); QueryPerformanceCounter(&c); } while (b == a && c.QuadPart - c0.QuadPart < f.QuadPart);
    moved = b != a;
    SAY("SharedTime/tick_moves", "%d", moved);
    /* 一格多大：接着看 10 次变化，最小一步、最大一步（被换下去的话会大，只问在不在 100 毫秒以内） */
    for (i = 0; moved && i < 10; i++)
    {
        start = b; QueryPerformanceCounter(&c0);
        do { b = GetTickCount(); QueryPerformanceCounter(&c); } while (b == start && c.QuadPart - c0.QuadPart < f.QuadPart);
        step = b - start;
        if (step < low) low = step;
        if (step > high) high = step;
    }
    SAY("SharedTime/tick_step", "low_10_to_16=%d high_under_100=%d", low >= 10 && low <= 16, high < 100);
    /* GetTickCount64 的低 32 位就是 GetTickCount（两次中间可能刚好走一格，试 3 次） */
    for (n = 0; n < 3 && !same; n++) { t64 = GetTickCount64(); same = (DWORD)t64 == GetTickCount(); }
    SAY("SharedTime/tick64_low_part_is_tick_count", "%d", same);
    /* 和中断时间是同一个钟：毫秒数差不过两格 */
    pQueryInterruptTime = base ? (void *)GetProcAddress(base, "QueryInterruptTime") : NULL;
    if (pQueryInterruptTime)
    {
        t64 = GetTickCount64(); pQueryInterruptTime(&it);
        diff = (LONGLONG)(it / 10000) - (LONGLONG)t64;
        SAY("SharedTime/tick_same_clock_as_interrupt_time", "%d", diff >= -32 && diff <= 32);
        /* 不算睡眠的中断时间不比算睡眠的大 */
        /* 先调完再打：参数的求值次序 C 不管 */
        pQueryInterruptTime(&it); ok = QueryUnbiasedInterruptTime(&unbiased);
        SAY("SharedTime/unbiased_not_after_interrupt_time", "%d %d", ok, unbiased > 0 && unbiased <= it + 320000);
    }
    else SAY("SharedTime/tick_same_clock_as_interrupt_time", "no_QueryInterruptTime");
}

#include "q_processor.h"

static HANDLE process_token(ULONG access) { HANDLE t; return OpenProcessToken(GetCurrentProcess(), access, &t) ? t : NULL; }
#include "q_token.h"

static void q_info(void)
{
    q_process_info();
    q_system_info();
    q_token();
    q_token_open();
    q_system_time();
    q_tick_count();
    q_processor();
}

/* 文档「NtQuerySection」：基址、分配属性、大小。页面没写类别的编号，0 是试出来的：结果和页面上的结构对得上 */
/* 文档「NtOpenDirectoryObject」「Object directories」 */
/* 名字空间的题的准备动作（host.h 的 named_*）：会话的 BaseNamedObjects 在哪，在那里建一个有名字的 section、一个事件 */
static const char *named_objects(void)
{
    static char path[64]; DWORD session = 0;
    ProcessIdToSessionId(GetCurrentProcessId(), &session);
    /* snprintf 而不是 sprintf、strcpy：MSVC 不报 C4996 */
    if (session) snprintf(path, sizeof(path), "\\Sessions\\%lu\\BaseNamedObjects", (unsigned long)session); else snprintf(path, sizeof(path), "\\BaseNamedObjects");
    return path;
}
static HANDLE named_section(const char *name) { char full[96]; snprintf(full, sizeof(full), "Local\\%s", name); return CreateFileMappingA(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x1000, full); }
static HANDLE named_event(const char *name) { char full[96]; snprintf(full, sizeof(full), "Local\\%s", name); return CreateEventA(NULL, TRUE, FALSE, full); }
#include "q_names.h"
#include "q_event.h"
#include "q_timer.h"
#include "q_alert.h"
#include "q_stat.h"

/* 文档「ZwOpenKeyEx」：选项 8 是 REG_OPTION_OPEN_LINK（winnt.h 的公开常量） */
static void q_open_key_ex(void)
{
    HKEY root; HANDLE k = NULL, link = NULL, h; USTR u; OATTR o; ULONG disp; NTS s;
#define KEY_TRY(id, options) do { h = NULL; s = pNtOpenKeyEx(&h, KEY_READ, &o, options); st("NtOpenKeyEx/" id, s); if (!s) pNtClose(h); } while (0)
    if (RegOpenKeyExW(HKEY_CURRENT_USER, L"Software", 0, KEY_ALL_ACCESS, &root)) return;
    ustr(&u, L"KeainieAnswers"); oattr(&o, root, &u);
    KEY_TRY("missing", 0);
    if (!pNtCreateKey(&k, KEY_ALL_ACCESS, &o, 0, NULL, REG_OPTION_VOLATILE, &disp)) {
        KEY_TRY("ok", 0);
        KEY_TRY("open_link_on_plain_key", 8);
        KEY_TRY("volatile_option", 1);
        KEY_TRY("bad_options", 0x1000);
        ustr(&u, L"KeainieAnswers\\x\\y"); KEY_TRY("missing_parent", 0);
        ustr(&u, L"KeainieAnswers\\"); KEY_TRY("trailing_slash", 0);
        ustr(&u, L""); KEY_TRY("empty_name_with_root", 0);
        ustr(&u, L"link"); oattr(&o, k, &u);
        s = pNtCreateKey(&link, KEY_ALL_ACCESS, &o, 0, NULL, REG_OPTION_VOLATILE | REG_OPTION_CREATE_LINK, &disp); /* 没写指向哪里的符号链接 */
        st("NtOpenKeyEx/make_link", s);
        if (!s) { KEY_TRY("link_without_target", 0); KEY_TRY("link_itself", 8); 
                  o.Attributes |= 0x100; /* OBJ_OPENLINK */ KEY_TRY("link_itself_with_attribute", 8); KEY_TRY("link_attribute_only", 0);
                  o.Attributes &= ~0x100u; pNtDeleteKey(link); pNtClose(link); }
        pNtDeleteKey(k); pNtClose(k);
    }
    ustr(&u, L"\\Registry\\Machine"); oattr(&o, NULL, &u); KEY_TRY("machine", 0);
    ustr(&u, L"\\Registry\\KeainieMissing"); KEY_TRY("registry_missing", 0);
    ustr(&u, L"Registry\\Machine"); KEY_TRY("relative_without_root", 0);
    h = NULL; st("NtOpenKeyEx/null_attributes", pNtOpenKeyEx(&h, KEY_READ, NULL, 0));
    RegCloseKey(root);
}

static DWORD WINAPI waits(void *ev) { WaitForSingleObject(ev, INFINITE); return 3; }

static HANDLE start_child(int what)
{
    WCHAR exe[MAX_PATH], line[MAX_PATH + 32]; STARTUPINFOW si; PROCESS_INFORMATION pi;

    memset(&si, 0, sizeof(si)); si.cb = sizeof(si);
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    swprintf(line, MAX_PATH + 32, L"\"%ls\" child %d", exe, what);
    if (!CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return NULL;
    CloseHandle(pi.hThread);
    return pi.hProcess;
}
static ULONG exit_code(HANDLE process) { DWORD code = 0; WaitForSingleObject(process, 10000); GetExitCodeProcess(process, &code); return code; }
static void rest(void) { Sleep(60000); }
/* 开的线程都停在 waits 里，等各自的事件；end_thread 触发它，线程返回 3 */
static struct { HANDLE thread, event; } resting[8];
static unsigned resting_count;
static HANDLE start_thread(void)
{
    HANDLE ev = CreateEventW(NULL, TRUE, FALSE, NULL), t = CreateThread(NULL, 0, waits, ev, 0, NULL);
    if (t && resting_count < ARRAYSIZE(resting)) { resting[resting_count].thread = t; resting[resting_count].event = ev; resting_count++; }
    return t;
}
static void end_thread(HANDLE thread)
{
    unsigned i;
    for (i = 0; i < resting_count; i++) if (resting[i].thread == thread) SetEvent(resting[i].event);
    WaitForSingleObject(thread, 5000);
}
static ULONG_PTR thread_start_address(void) { return (ULONG_PTR)waits; }
/* 文档「PE Format」：DOS 头的 e_lfanew 指到 PE 头，可选头里的 AddressOfEntryPoint 是入口相对映像基址的偏移 */
static ULONG_PTR exe_entry(void)
{
    BYTE *base = (BYTE *)GetModuleHandleW(NULL);
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(base + ((IMAGE_DOS_HEADER *)base)->e_lfanew);
    return (ULONG_PTR)(base + nt->OptionalHeader.AddressOfEntryPoint);
}
static ULONG thread_exit_code(HANDLE thread) { DWORD code = 0; WaitForSingleObject(thread, 5000); GetExitCodeThread(thread, &code); return code; }
#include "q_terminate.h"
#include "q_spawn.h"
#include "q_env.h"
#include "q_thread.h"
#include "q_dup.h"
#include "q_pipe.h"
#include "q_position.h"
#include "q_listdir.h"
#include "q_wait.h"
#include "q_waitmany.h"
#include "q_sync.h"
#include "q_atom.h"
#include "q_fsctl.h"
#include "q_delay.h"
#include "q_locale.h"
#include "q_procinfo.h"
#include "q_object.h"
#include "q_link.h"
static void q_thread(void) { q_thread_info(); }
#include "q_exception.h"
#include "q_process.h"
#include "q_iocp.h"
#include "q_suspend.h"
#include "q_listen.h"
#include "q_keyed.h"
#include "q_more.h"

/* answers.exe machine：这台机器是什么样的（不算答案，ADR 0153）。栈用完那道题在 Server 2025 的某些机器上把整个程序弄崩，
 * 对比崩的和不崩的差在哪：处理器（CPUID 指令的品牌字符串，Intel、AMD 的公开手册）；系统开着哪些扩展寄存器
 * （文档「GetEnabledXStateFeatures」）；带上它们的整份线程上下文要多大（文档「InitializeContext」）；
 * 栈用完时离预留的底还剩多少、交异常用掉多少栈。最后一样会在崩的机器上崩，所以放最后、先把前面的打出来 */
#ifndef CONTEXT_XSTATE /* 32 位的 mingw-w64 头文件没有；64 位的是 CONTEXT_AMD64 | 0x40，32 位照同样的位 */
#define CONTEXT_XSTATE (CONTEXT_i386 | 0x40)
#endif
#ifndef _MSC_VER /* 要 q_exception.h 里只有 gcc 编得过的东西（overflow 这些） */
static int machine(void)
{
    unsigned r[12] = { 0 }, top = cpuid_top(0x80000000); char brand[49] = { 0 }; DWORD length = 0; struct overflow o;
    BOOL (WINAPI *init)(void *, DWORD, CONTEXT **, DWORD *) = (void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "InitializeContext");
    int i;

    if (top >= 0x80000004) {
        for (i = 0; i < 3; i++) cpuid(0x80000002 + i, &r[i * 4]);
        memcpy(brand, r, 48);
    }
    printf("machine\tcpu=%s\n", brand);
    printf("machine\txstate_features=%llx\n", HEX(enabled_xstate()));
    if (init) init(NULL, CONTEXT_ALL | CONTEXT_XSTATE, NULL, &length); /* 缓冲区给空的：答要多大 */
    printf("machine\tcontext_with_xstate=%lx plain=%lx\n", (unsigned long)length, (unsigned long)sizeof(CONTEXT));
    AddVectoredExceptionHandler(1, on_overflow);
    deep_done = CreateEventW(NULL, TRUE, FALSE, NULL); deep_checked = CreateEventW(NULL, TRUE, FALSE, NULL);
    printf("machine\toverflow_start\n");
    o = overflow(0x40000, 0);
    printf("machine\toverflow hits=%ld fault_left=%llx limit_left=%llx fault_sp_left=%llx handler_left=%llx dispatch_used=%llx exit=%lx\n",
           (long)deep_ex.hits, HEX(o.fault_left), HEX(o.limit_left),
           HEX(deep_ex.fault_sp - (deep_ex.limit - o.limit_left)), HEX(deep_ex.handler_sp - (deep_ex.limit - o.limit_left)),
           HEX(deep_ex.fault_sp - deep_ex.handler_sp), (unsigned long)o.exit);
    return 0;
}
#endif

/* 在这里跑 single.c 编成的小 dll，答案要和整卷一样（answers.yml 会比） */
static void *WINAPI from_ntdll(const char *name) { return (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), name); }
static void WINAPI print_answer(const char *question, const char *answer) { printf("%s\t%s\n", question, answer); }
static HANDLE WINAPI host_new_handle(void) { return new_handle(); }
static void WINAPI host_protect_handle(HANDLE h, int on) { protect_handle(h, on); }
static int WINAPI host_handle_is_open(HANDLE h) { return handle_is_open(h); }
static int WINAPI host_event_is_set(HANDLE h) { return event_is_set(h); }
static HANDLE WINAPI host_weaker_handle(HANDLE h, ULONG access) { return weaker_handle(h, access); }
static void WINAPI host_set_file(const char *text) { set_file(text); }
static HANDLE WINAPI host_new_image(const void *bytes, ULONG n, ULONG access) { return new_image(bytes, n, access); }
static HANDLE WINAPI host_open_file(ULONG access, int keeps_position) { return open_file(access, keeps_position); }
static const char *WINAPI host_file_text(void) { return file_text(); }
static LONGLONG WINAPI host_file_position(HANDLE h) { return file_position(h); }
static HANDLE WINAPI host_start_child(int what) { return start_child(what); }
static ULONG WINAPI host_exit_code(HANDLE h) { return exit_code(h); }
static void WINAPI host_rest(void) { rest(); }
static HANDLE WINAPI host_start_thread(void) { return start_thread(); }
static ULONG WINAPI host_thread_exit_code(HANDLE h) { return thread_exit_code(h); }
static HANDLE WINAPI host_open_pipe(void) { return open_pipe(); }
static HANDLE WINAPI host_pipe_reader(void) { return pipe_reader(); }
static const char *WINAPI host_pipe_text(void) { return pipe_text(); }
static HANDLE WINAPI host_open_console(void) { return open_console(); }
static const char *WINAPI host_console_text(HANDLE h) { return console_text(h); }
static const char *WINAPI host_half_readable(void) { return half_readable(); }
static const char *WINAPI host_named_objects(void) { return named_objects(); }
static HANDLE WINAPI host_named_section(const char *name) { return named_section(name); }
static HANDLE WINAPI host_named_event(const char *name) { return named_event(name); }
static void WINAPI host_process_facts(ULONG_PTR *f) { process_facts(f); }
static void WINAPI host_system_facts(ULONG_PTR *f) { system_facts(f); }
static LONGLONG WINAPI host_file_time(void) { return file_time(); }
static void WINAPI host_wait_ms(ULONG ms) { wait_ms(ms); }
static ULONG_PTR WINAPI host_thread_start_address(void) { return thread_start_address(); }
static ULONG_PTR WINAPI host_exe_entry(void) { return exe_entry(); }
static HANDLE WINAPI host_process_token(ULONG access) { return process_token(access); }
static const char *WINAPI host_test_path(void) { return test_path(); }
static HANDLE WINAPI host_open_nul(void) { return open_nul(); }
static void WINAPI host_end_thread(HANDLE h) { end_thread(h); }
static int single(const WCHAR *dll)
{
    static const struct host host = { from_ntdll, print_answer, host_new_handle, host_protect_handle, host_handle_is_open, host_event_is_set, host_weaker_handle,
                                      host_set_file, host_open_file, host_file_text, host_file_position,
                                      host_start_child, host_exit_code, host_rest, host_start_thread, host_thread_exit_code,
                                      host_open_pipe, host_pipe_reader, host_pipe_text, host_open_console, host_console_text, host_half_readable, host_new_image,
                                      host_named_objects, host_named_section, host_named_event,
                                      host_process_facts, host_system_facts, host_file_time, host_wait_ms,
                                      host_thread_start_address, host_end_thread, host_exe_entry,
                                      host_process_token, host_test_path, host_open_nul };
    HMODULE m = LoadLibraryW(dll); int (WINAPI *run)(const struct host *, const char *) = m ? (void *)GetProcAddress(m, "run") : NULL;

    if (!run) { fprintf(stderr, "装不进 single.dll：%lu\n", GetLastError()); return 2; }
    return run(&host, "NtClose") || run(&host, "NtWriteFile") || run(&host, "NtTerminateProcess") || run(&host, "NtAllocateVirtualMemory") ||
           run(&host, "NtCreateSection") || run(&host, "NtMapViewOfSection") || run(&host, "NtOpenDirectoryObject") || run(&host, "NtOpenSection") ||
           run(&host, "NtQueryInformationProcess") || run(&host, "NtQuerySystemInformation") || run(&host, "NtQuerySystemTime") ||
           run(&host, "NtQueryInformationThread") || run(&host, "NtQueryInformationToken") || run(&host, "NtOpenProcessToken")
               || run(&host, "NtQueryVolumeInformationFile") || run(&host, "NtQueryAttributesFile")
               || run(&host, "NtOpenFile") || run(&host, "NtCreateFile") || run(&host, "NtCreateEvent") || run(&host, "NtDuplicateObject") ||
               run(&host, "NtReadFile") || run(&host, "NtCreateNamedPipeFile") || run(&host, "NtQueryInformationFile") ||
               run(&host, "NtSetInformationFile") || run(&host, "NtQueryDirectoryFile") || run(&host, "NtWaitForSingleObject") || run(&host, "NtFsControlFile") ||
               run(&host, "NtDelayExecution") || run(&host, "NtQueryObject") || run(&host, "NtSetInformationObject") || run(&host, "NtOpenSymbolicLinkObject");
}

int main(void)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll"); WCHAR tmp[MAX_PATH], *dll = NULL, *only = NULL; int missing = 0;
#define GET(f) do { p##f = (void *)GetProcAddress(nt, #f); if (!p##f) { fprintf(stderr, "没有 %s\n", #f); missing = 1; } } while (0)
    GET(NtClose); GET(NtAllocateVirtualMemory); GET(NtFreeVirtualMemory); GET(NtProtectVirtualMemory); GET(NtQueryVirtualMemory);
    GET(NtCreateSection); GET(NtMapViewOfSection); GET(NtUnmapViewOfSection); GET(NtCreateFile); GET(NtOpenFile); GET(NtWriteFile);
    GET(NtQueryAttributesFile); GET(NtQueryVolumeInformationFile); GET(NtCreateKey); GET(NtOpenKey); GET(NtSetValueKey); GET(NtQueryValueKey);
    GET(NtDeleteKey); GET(NtEnumerateKey); GET(NtEnumerateValueKey); GET(NtQueryKey); GET(NtQueryInformationProcess); GET(NtQueryInformationToken); GET(NtOpenProcessToken); GET(NtOpenProcessTokenEx); GET(NtQuerySystemInformation); GET(NtOpenProcess); GET(NtReadVirtualMemory); GET(NtQuerySystemTime); GET(NtQueryPerformanceCounter);
    GET(NtQuerySection); GET(NtOpenDirectoryObject); GET(NtOpenSection); GET(NtCreateEvent); GET(NtDuplicateObject); GET(NtReadFile); GET(NtCreateNamedPipeFile); GET(NtQueryInformationFile); GET(NtWaitForSingleObject); GET(NtWaitForMultipleObjects); GET(NtDelayExecution); GET(NtQueryObject); GET(NtSetInformationObject); GET(NtOpenSymbolicLinkObject); GET(NtQuerySymbolicLinkObject); GET(NtSetInformationFile); GET(NtOpenKeyEx); GET(NtQueryInformationThread);
    GET(NtTerminateProcess); GET(NtFsControlFile); GET(NtQueryDirectoryFile);
    GET(NtCreateMutant); GET(NtReleaseMutant); GET(NtQueryMutant); GET(NtCreateSemaphore); GET(NtReleaseSemaphore); GET(NtQuerySemaphore); GET(NtSetEvent); GET(NtResetEvent); GET(NtClearEvent);
    GET(NtAddAtom); GET(NtFindAtom); GET(NtDeleteAtom); GET(NtQueryInformationAtom);
    if (missing) return 2;
    { int argc = 0; WCHAR **argv = CommandLineToArgvW(GetCommandLineW(), &argc);
      if (argv && argc >= 3 && !wcscmp(argv[1], L"spawn")) return spawn_child(argc, argv);
      if (argv && argc >= 3 && !wcscmp(argv[1], L"env")) return env_child(argc, argv);
      if (argv && argc == 3 && !wcscmp(argv[1], L"child")) return child(_wtoi(argv[2]));
      if (argv && argc == 4 && !wcscmp(argv[1], L"lockchild")) return lock_child(_wtoi(argv[2]), argv[3]);
      if (argv && argc == 3 && !wcscmp(argv[1], L"shmchild")) return shm_child(argv[2]);
      if (argv && argc == 4 && !wcscmp(argv[1], L"killchild")) return xproc_child(_wtoi(argv[2]), argv[3]);
      if (argv && argc == 4 && !wcscmp(argv[1], L"namedchild")) return named_child(_wtoi(argv[2]), (DWORD)wcstoul(argv[3], NULL, 10));
      if (argv && argc == 3 && !wcscmp(argv[1], L"only")) only = argv[2];
      if (argv && argc == 2 && !wcscmp(argv[1], L"crash")) return crash();
      if (argv && argc >= 3 && !wcscmp(argv[1], L"fastfail")) return fastfail_child(argc, argv);
#ifndef _MSC_VER
      if (argv && argc == 2 && !wcscmp(argv[1], L"machine")) { setvbuf(stdout, NULL, _IONBF, 0); return machine(); }
#endif
      if (argv && argc == 2 && !wcscmp(argv[1], L"overflow")) { setvbuf(stdout, NULL, _IONBF, 0); q_overflow(); return 0; }
      if (argv && argc == 3 && !wcscmp(argv[1], L"single")) dll = argv[2]; }
    setvbuf(stdout, NULL, _IONBF, 0); /* 中途崩溃时前面的答案也留得住 */
    { int argc = 0; WCHAR **argv = CommandLineToArgvW(GetCommandLineW(), &argc); if (argv && argc == 3 && !wcscmp(argv[1], L"part")) return !more_part(argv[2]); }
    GetTempPathW(MAX_PATH, tmp);
    swprintf(dir, MAX_PATH * 2, L"%lskeainie-answers-%lu", tmp, GetCurrentProcessId());
    if (!CreateDirectoryW(dir, NULL)) { fprintf(stderr, "建不了临时文件夹\n"); return 2; }
    if (dll) { missing = single(dll); delete_images(); DeleteFileW(test_file()); RemoveDirectoryW(dir); return missing; }
    /* 只问一组（本机先试、对底座单问）：开子进程、列文件夹、同时等几个、信号量和互斥体、全局原子、真程序要的文件信息、锁文件、改文件尾、映射文件共享、别的进程结束以后、共享方式 */
    if (only) {
        int known = more_part(only) || !wcscmp(only, L"CreateProcess") || !wcscmp(only, L"NtQueryDirectoryFile") || !wcscmp(only, L"NtWaitForMultipleObjects") || !wcscmp(only, L"Sync") || !wcscmp(only, L"Atom") || !wcscmp(only, L"FileInfo") || !wcscmp(only, L"Lock") || !wcscmp(only, L"Eof") || !wcscmp(only, L"Shm") || !wcscmp(only, L"Xproc") || !wcscmp(only, L"Share") || !wcscmp(only, L"Flush") || !wcscmp(only, L"Capacity") || !wcscmp(only, L"Dispose") || !wcscmp(only, L"Named") || !wcscmp(only, L"Timer") || !wcscmp(only, L"Alert") || !wcscmp(only, L"Stat") || !wcscmp(only, L"Process") || !wcscmp(only, L"IoCompletion") || !wcscmp(only, L"Suspend") || !wcscmp(only, L"PipeListen") || !wcscmp(only, L"Keyed");
        if (!wcscmp(only, L"CreateProcess")) { q_spawn(); q_env(); }
        if (!wcscmp(only, L"NtQueryDirectoryFile")) { q_listdir(); DeleteFileW(test_file()); }
        if (!wcscmp(only, L"NtWaitForMultipleObjects")) q_waitmany();
        if (!wcscmp(only, L"Sync")) q_sync();
        if (!wcscmp(only, L"Atom")) q_atom();
        if (!wcscmp(only, L"FileInfo")) { q_fileinfo(); DeleteFileW(test_file()); }
        if (!wcscmp(only, L"Lock")) q_lock();
        if (!wcscmp(only, L"Eof")) q_eof();
        if (!wcscmp(only, L"Shm")) q_shm();
        if (!wcscmp(only, L"Xproc")) q_xproc();
        if (!wcscmp(only, L"Named")) q_named();
        if (!wcscmp(only, L"Timer")) q_timer();
        if (!wcscmp(only, L"Alert")) q_alert();
        if (!wcscmp(only, L"Process")) { q_process(); q_process_list(); }
        if (!wcscmp(only, L"IoCompletion")) q_iocp();
        if (!wcscmp(only, L"Suspend")) q_suspend();
        if (!wcscmp(only, L"PipeListen")) q_listen();
        if (!wcscmp(only, L"Keyed")) q_keyed();
        if (!wcscmp(only, L"Stat")) q_stat();
        if (!wcscmp(only, L"Share")) q_share();
        /* q_share.h 第二批，单独核对目录和同步权限，不起子进程。 */
        if (!wcscmp(only, L"ShareMore")) { known = 1; share_more(); }
        if (!wcscmp(only, L"Flush")) q_flush();
        if (!wcscmp(only, L"Capacity")) q_capacity();
        if (!wcscmp(only, L"Dispose")) q_dispose();
        RemoveDirectoryW(dir);
        if (!known) { fprintf(stderr, "没有这一组\n"); return 2; }
        printf("END\tok\n");
        return 0;
    }
    q_close(); q_memory(); q_sections(); q_images(); q_image(); q_image_copy(); q_start_memory(); q_peb_processors(); q_guard(); q_file(); q_write(); q_read(); q_pipe(); q_position_query(); q_position_set(); q_listdir(); q_wait(); q_waitmany(); q_sync(); q_atom(); q_delay(); q_object_query(); q_object_set(); q_link(); q_registry(); q_info(); q_locale(); q_procinfo();
    q_directory(); q_open_section(); q_event(); q_open_key_ex(); q_thread(); q_dup(); q_terminate(); q_spawn(); q_env(); q_fsctl(); q_exception();
    /* 真程序要的文件题（ADR 0241）放在最后：它改名、删掉测试文件，放前面会改了后面文件题看到的（NTFS 给新建的小文件的分配量不一样） */
    q_fileinfo();
    q_lock();
    q_eof();
    q_shm();
    q_xproc();
    q_share();
    q_flush();
    q_capacity();
    q_dispose();
    q_process();
    q_process_list();
    q_iocp();
    q_suspend();
    q_listen();
    q_keyed();
    q_basic();
    q_dispose2();
    q_hardlink();
    q_hardlink2();
    q_fastfail();
    q_timer_resolution();
    q_named();
    q_timer();
    q_alert();
    q_stat();
    q_more();
    delete_images(); DeleteFileW(test_file());
    RemoveDirectoryW(dir);
    printf("END\tok\n");
    return 0;
}
