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
static NTS (NTAPI *pNtQueryInformationProcess)(HANDLE, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtQueryInformationToken)(HANDLE, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtQuerySystemInformation)(int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtQuerySystemTime)(LARGE_INTEGER *);

static void st(const char *id, NTS s) { printf("%s\t%08lX\n", id, (unsigned long)s); }
#define SAY(id, ...) do { printf("%s\t", id); printf(__VA_ARGS__); printf("\n"); } while (0)
#define HEX(x) ((unsigned long long)(x))

static void ustr(USTR *u, const WCHAR *s) { u->Buffer = (WCHAR *)s; u->Length = (USHORT)(wcslen(s) * 2); u->MaximumLength = u->Length + 2; }
static void oattr(OATTR *o, HANDLE root, USTR *name)
{
    memset(o, 0, sizeof(*o));
    o->Length = sizeof(*o); o->RootDirectory = root; o->ObjectName = name; o->Attributes = OBJ_CASE_INSENSITIVE;
}

static void q_close(void)
{
    HANDLE h = CreateEventW(NULL, TRUE, FALSE, NULL);
    st("NtClose/ok", pNtClose(h));
    st("NtClose/twice", pNtClose(h));
    st("NtClose/null", pNtClose(NULL));
    st("NtClose/current_process", pNtClose(CUR));
    st("NtClose/current_thread", pNtClose((HANDLE)(LONG_PTR)-2));
    st("NtClose/unaligned_garbage", pNtClose((HANDLE)(ULONG_PTR)0x7ffffff3));
}

static void region(const char *id, void *at, void *base)
{
    MEMORY_BASIC_INFORMATION m; SIZE_T got = 0;
    NTS s = pNtQueryVirtualMemory(CUR, at, 0, &m, sizeof(m), &got);
    if (s) { st(id, s); return; }
    SAY(id, "base=%llx alloc=%llx aprot=%lx size=%llx state=%lx prot=%lx type=%lx", HEX((char *)m.BaseAddress - (char *)base),
        m.AllocationBase ? HEX((char *)m.AllocationBase - (char *)base) : 0, m.AllocationProtect, HEX(m.RegionSize), m.State, m.Protect, m.Type);
}

static void q_memory(void)
{
    void *p = NULL, *q; SIZE_T n = 1, m; NTS s; ULONG old = 0; MEMORY_BASIC_INFORMATION mi;

    s = pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
    SAY("NtAllocateVirtualMemory/one_byte", "%08lX size=%llx align64k=%d zero=%d", (unsigned long)s, HEX(n), !((ULONG_PTR)p & 0xffff), p && !*(char *)p);
    m = 0; s = pNtFreeVirtualMemory(CUR, &p, &m, MEM_RELEASE);
    SAY("NtFreeVirtualMemory/release", "%08lX size=%llx", (unsigned long)s, HEX(m));
    m = 0; st("NtFreeVirtualMemory/release_twice", pNtFreeVirtualMemory(CUR, &p, &m, MEM_RELEASE));

    p = NULL; n = 0; st("NtAllocateVirtualMemory/zero_size", pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_COMMIT, PAGE_READWRITE));
    p = NULL; n = 4096; st("NtAllocateVirtualMemory/no_type", pNtAllocateVirtualMemory(CUR, &p, 0, &n, 0, PAGE_READWRITE));
    p = NULL; n = 4096; st("NtAllocateVirtualMemory/bad_type", pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_COMMIT | 0x4, PAGE_READWRITE));
    p = NULL; n = 4096; st("NtAllocateVirtualMemory/no_protect", pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_COMMIT, 0));
    p = NULL; n = 4096; st("NtAllocateVirtualMemory/two_protects", pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_COMMIT, PAGE_READONLY | PAGE_READWRITE));
    p = NULL; n = 4096; st("NtAllocateVirtualMemory/writecopy", pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_COMMIT, PAGE_WRITECOPY));
    p = NULL; n = 4096; st("NtAllocateVirtualMemory/bad_handle", pNtAllocateVirtualMemory((HANDLE)(ULONG_PTR)0x7ffffff0, &p, 0, &n, MEM_COMMIT, PAGE_READWRITE));
    n = 4096; st("NtAllocateVirtualMemory/null_base_pointer", pNtAllocateVirtualMemory(CUR, NULL, 0, &n, MEM_COMMIT, PAGE_READWRITE));
    p = NULL; st("NtAllocateVirtualMemory/null_size_pointer", pNtAllocateVirtualMemory(CUR, &p, 0, NULL, MEM_COMMIT, PAGE_READWRITE));

    /* 一段 128 KB 的预留，分别提交、改保护、取消提交，再看每一块的状态 */
    p = NULL; n = 0x20000;
    s = pNtAllocateVirtualMemory(CUR, &p, 0, &n, MEM_RESERVE, PAGE_READWRITE);
    SAY("NtAllocateVirtualMemory/reserve_128k", "%08lX size=%llx", (unsigned long)s, HEX(n));
    if (s) return;
    region("NtQueryVirtualMemory/reserved", p, p);
    q = (char *)p + 0x1234; n = 0x1000;
    s = pNtAllocateVirtualMemory(CUR, &q, 0, &n, MEM_COMMIT, PAGE_READWRITE);
    SAY("NtAllocateVirtualMemory/commit_unaligned", "%08lX offset=%llx size=%llx", (unsigned long)s, HEX((char *)q - (char *)p), HEX(n));
    region("NtQueryVirtualMemory/committed_middle", (char *)p + 0x1800, p);
    region("NtQueryVirtualMemory/reserved_head", p, p);
    q = (char *)p + 0x1000; n = 1;
    s = pNtProtectVirtualMemory(CUR, &q, &n, PAGE_READONLY, &old);
    SAY("NtProtectVirtualMemory/one_byte", "%08lX offset=%llx size=%llx old=%lx", (unsigned long)s, HEX((char *)q - (char *)p), HEX(n), old);
    region("NtQueryVirtualMemory/after_protect", (char *)p + 0x1000, p);
    q = p; n = 0x1000; st("NtProtectVirtualMemory/not_committed", pNtProtectVirtualMemory(CUR, &q, &n, PAGE_READONLY, &old));
    q = (char *)p + 0x1000; n = 0x1000; st("NtProtectVirtualMemory/bad_protect", pNtProtectVirtualMemory(CUR, &q, &n, 0, &old));
    q = (char *)p + 0x1000; n = 0x1000; st("NtProtectVirtualMemory/null_old", pNtProtectVirtualMemory(CUR, &q, &n, PAGE_READWRITE, NULL));
    q = (char *)p + 0x1000; n = 0; st("NtProtectVirtualMemory/zero_size", pNtProtectVirtualMemory(CUR, &q, &n, PAGE_READWRITE, &old));
    q = (char *)p + 0x1000; n = 0x1000;
    s = pNtFreeVirtualMemory(CUR, &q, &n, MEM_DECOMMIT);
    SAY("NtFreeVirtualMemory/decommit", "%08lX size=%llx", (unsigned long)s, HEX(n));
    region("NtQueryVirtualMemory/after_decommit", (char *)p + 0x1000, p);
    q = (char *)p + 0x1000; n = 0; st("NtFreeVirtualMemory/release_from_middle", pNtFreeVirtualMemory(CUR, &q, &n, MEM_RELEASE));
    q = p; n = 0x40000; st("NtFreeVirtualMemory/release_too_big", pNtFreeVirtualMemory(CUR, &q, &n, MEM_RELEASE));
    q = p; n = 0; st("NtFreeVirtualMemory/no_type", pNtFreeVirtualMemory(CUR, &q, &n, 0));
    q = p; n = 0; st("NtFreeVirtualMemory/both_types", pNtFreeVirtualMemory(CUR, &q, &n, MEM_DECOMMIT | MEM_RELEASE));
    q = p; n = 0x10000;
    s = pNtFreeVirtualMemory(CUR, &q, &n, MEM_RELEASE);
    SAY("NtFreeVirtualMemory/release_first_half", "%08lX size=%llx", (unsigned long)s, HEX(n));
    region("NtQueryVirtualMemory/second_half", (char *)p + 0x10000, p);
    q = (char *)p + 0x10000; n = 0; pNtFreeVirtualMemory(CUR, &q, &n, MEM_RELEASE);
    st("NtQueryVirtualMemory/short_buffer", pNtQueryVirtualMemory(CUR, p, 0, &mi, sizeof(mi) - 1, NULL));
    st("NtQueryVirtualMemory/kernel_address", pNtQueryVirtualMemory(CUR, (void *)(LONG_PTR)-65536, 0, &mi, sizeof(mi), NULL));
}

static void q_section(void)
{
    HANDLE h = NULL, ro = NULL; LARGE_INTEGER size, off; void *p = NULL, *q = NULL; SIZE_T n = 0; NTS s;

    size.QuadPart = 0; st("NtCreateSection/zero_size", pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, NULL));
    st("NtCreateSection/no_size", pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, NULL, PAGE_READWRITE, SEC_COMMIT, NULL));
    size.QuadPart = 0x1001; st("NtCreateSection/no_attributes", pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, 0, NULL));
    size.QuadPart = 0x1001; st("NtCreateSection/bad_protect", pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, &size, 0, SEC_COMMIT, NULL));
    size.QuadPart = 0x1001; s = pNtCreateSection(&h, SECTION_ALL_ACCESS, NULL, &size, PAGE_READWRITE, SEC_COMMIT, NULL);
    st("NtCreateSection/pagefile", s);
    if (s) return;
    s = pNtMapViewOfSection(h, CUR, &p, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE);
    SAY("NtMapViewOfSection/whole", "%08lX size=%llx align64k=%d", (unsigned long)s, HEX(n), !((ULONG_PTR)p & 0xffff));
    region("NtQueryVirtualMemory/mapped", p, p);
    n = 0; s = pNtMapViewOfSection(h, CUR, &q, 0, 0, NULL, &n, 1, 0, PAGE_READONLY);
    if (!s) { *(volatile char *)p = 42; SAY("NtMapViewOfSection/two_views_share", "%d", *(volatile char *)q); }
    st("NtUnmapViewOfSection/from_middle", pNtUnmapViewOfSection(CUR, (char *)q + 0x10));
    st("NtUnmapViewOfSection/twice", pNtUnmapViewOfSection(CUR, q));
    q = NULL; n = 0; off.QuadPart = 0x1000; st("NtMapViewOfSection/offset_not_64k", pNtMapViewOfSection(h, CUR, &q, 0, 0, &off, &n, 1, 0, PAGE_READWRITE));
    q = NULL; n = 0x10000; st("NtMapViewOfSection/too_big", pNtMapViewOfSection(h, CUR, &q, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE));
    q = NULL; n = 0; st("NtMapViewOfSection/bad_inherit", pNtMapViewOfSection(h, CUR, &q, 0, 0, NULL, &n, 0, 0, PAGE_READWRITE));
    size.QuadPart = 0x1000;
    if (!pNtCreateSection(&ro, SECTION_ALL_ACCESS, NULL, &size, PAGE_READONLY, SEC_COMMIT, NULL)) {
        q = NULL; n = 0; st("NtMapViewOfSection/write_view_of_readonly", pNtMapViewOfSection(ro, CUR, &q, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE));
        pNtClose(ro);
    }
    pNtUnmapViewOfSection(CUR, p);
    pNtClose(h);
    q = NULL; n = 0; st("NtMapViewOfSection/closed_section", pNtMapViewOfSection(h, CUR, &q, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE));
}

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
        { MEMORY_BASIC_INFORMATION m; pNtQueryVirtualMemory(CUR, p, 0, &m, sizeof(m), NULL);
          SAY("NtQueryVirtualMemory/image_header", "size=%llx aprot=%lx state=%lx prot=%lx type=%lx", HEX(m.RegionSize), m.AllocationProtect, m.State, m.Protect, m.Type);
          pNtQueryVirtualMemory(CUR, p + ((char *)(ULONG_PTR)q_image - self), 0, &m, sizeof(m), NULL);
          SAY("NtQueryVirtualMemory/image_code", "aprot=%lx state=%lx prot=%lx type=%lx", m.AllocationProtect, m.State, m.Protect, m.Type);
          pNtQueryVirtualMemory(CUR, p + ((char *)&anchor - self), 0, &m, sizeof(m), NULL);
          SAY("NtQueryVirtualMemory/image_data", "aprot=%lx state=%lx prot=%lx type=%lx", m.AllocationProtect, m.State, m.Protect, m.Type); }
        pNtUnmapViewOfSection(CUR, p);
    }
    pNtClose(h);
}

static WCHAR dir[MAX_PATH * 2];
static NTS create(const WCHAR *leaf, ACCESS_MASK access, ULONG disp, ULONG opts, HANDLE *h, IOSB *io)
{
    WCHAR path[MAX_PATH * 3]; USTR u; OATTR o;
    swprintf(path, MAX_PATH * 3, L"\\??\\%ls%ls", dir, leaf);
    ustr(&u, path); oattr(&o, NULL, &u); memset(io, 0xcc, sizeof(*io)); *h = NULL;
    return pNtCreateFile(h, access | SYNCHRONIZE, &o, io, NULL, 0, 7, disp, opts | FILE_SYNC, NULL, 0);
}
static void file(const char *id, const WCHAR *leaf, ACCESS_MASK access, ULONG disp, ULONG opts)
{
    HANDLE h; IOSB io; NTS s = create(leaf, access, disp, opts, &h, &io);
    if (s) st(id, s);
    else { SAY(id, "%08lX info=%llx", (unsigned long)s, HEX(io.Information)); pNtClose(h); }
}

/* 映射一份没有正在运行的 exe（自己的副本）：第一次映射时谁改重定位；节的内容比 VirtualSize 长时，多出来的在不在内存里 */
static void q_image_copy(void)
{
    char *self = (char *)GetModuleHandleW(NULL), *p = NULL; WCHAR me[MAX_PATH], path[MAX_PATH * 3]; HANDLE f, h = NULL; SIZE_T n = 0, size;
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(self + ((IMAGE_DOS_HEADER *)self)->e_lfanew), *nt2, disk;
    IMAGE_SECTION_HEADER *sec = IMAGE_FIRST_SECTION(nt); DWORD got, room, tail = 0; NTS s; int i;

    size = (nt->OptionalHeader.SizeOfImage + 0xfff) & ~(SIZE_T)0xfff;
    GetModuleFileNameW(NULL, me, MAX_PATH);
    swprintf(path, MAX_PATH * 3, L"%ls\\copy.exe", dir);
    if (!CopyFileW(me, path, TRUE)) return;
    f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) goto out;
    SetFilePointer(f, ((IMAGE_DOS_HEADER *)self)->e_lfanew, NULL, FILE_BEGIN);
    if (!ReadFile(f, &disk, sizeof(disk), &got, NULL) || got != sizeof(disk)) { CloseHandle(f); goto out; }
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
        SAY("NtMapViewOfSection/image_first_view", "%08lX moved=%d", (unsigned long)s, (ULONG_PTR)p != disk.OptionalHeader.ImageBase);
        SAY("NtMapViewOfSection/image_first_view_header", "base=%s", where(nt2->OptionalHeader.ImageBase, p, self, disk.OptionalHeader.ImageBase, size));
        SAY("NtMapViewOfSection/image_first_view_pointer", "points=%s", where(*(ULONG_PTR *)(p + ((char *)&anchor - self)), p, self, disk.OptionalHeader.ImageBase, size));
        SAY("NtMapViewOfSection/image_tail_after_virtual_size", "found=%d kept=%d", tail != 0, tail && !memcmp(p + tail, "tail", 4));
        pNtUnmapViewOfSection(CUR, p);
    }
    pNtClose(h);
out:
    DeleteFileW(path);
}

/* 改过文件头的几种副本，首选地址都先占住（除了 FREE_BASE）。看系统让不让映射、改不改重定位（ADR 0122 的更正） */
enum { NO_FLAG, NO_FLAG_STRIPPED, FLAG_STRIPPED, ZERO_BLOCK, ZERO_VSIZE, ODD_IMAGE_SIZE, SECTION_GAP, FREE_BASE,
       TAIL_4, TAIL_12, TAIL_16, TAIL_8_LONG, BAD_TYPE_FIRST, BAD_TYPE_LAST, EMPTY_DIR };
static int edit_image(BYTE *file, int kind)
{
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(file + ((IMAGE_DOS_HEADER *)file)->e_lfanew);
    IMAGE_SECTION_HEADER *sec = IMAGE_FIRST_SECTION(nt), *last = sec + nt->FileHeader.NumberOfSections - 1;
    IMAGE_DATA_DIRECTORY *rel = &nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_BASERELOC];
    int i;

    if (kind == NO_FLAG || kind == NO_FLAG_STRIPPED || kind == FREE_BASE) nt->OptionalHeader.DllCharacteristics &= ~0x40; /* DYNAMIC_BASE */
    if (kind == NO_FLAG_STRIPPED || kind == FLAG_STRIPPED) { nt->FileHeader.Characteristics |= IMAGE_FILE_RELOCS_STRIPPED; rel->VirtualAddress = rel->Size = 0; }
    if (kind == FREE_BASE) nt->OptionalHeader.ImageBase = sizeof(void *) == 8 ? (ULONG_PTR)0x23456ull << 16 : 0x23450000;
    if (kind == EMPTY_DIR) rel->VirtualAddress = rel->Size = 0; /* 没有「去掉重定位」的标志 */
    if (kind == ZERO_BLOCK || (kind >= TAIL_4 && kind <= BAD_TYPE_LAST)) {
        /* 重定位表后面多算几个字节进去（内容是零；TAIL_8_LONG 写一个装不下的长度），或者把第一项、最后一项改成不认识的类型 15 */
        DWORD extra = kind == TAIL_4 ? 4 : kind == TAIL_12 ? 12 : kind == TAIL_16 ? 16 : kind == ZERO_BLOCK || kind == TAIL_8_LONG ? 8 : 0;
        for (i = 0; i < nt->FileHeader.NumberOfSections; i++) {
            DWORD end = rel->VirtualAddress + rel->Size - sec[i].VirtualAddress; BYTE *tail = file + sec[i].PointerToRawData + end;
            if (rel->VirtualAddress < sec[i].VirtualAddress || end + extra > sec[i].SizeOfRawData || (end & 0xfff) + extra > 0x1000) continue;
            if (kind == BAD_TYPE_FIRST) { tail[-(int)rel->Size + 9] |= 0xf0; return 1; }
            if (kind == BAD_TYPE_LAST) { tail[-1] |= 0xf0; return 1; }
            memset(tail, 0, extra);
            if (kind == TAIL_8_LONG) tail[4] = 0x40;
            rel->Size += extra;
            if (sec[i].Misc.VirtualSize < end + extra) sec[i].Misc.VirtualSize = end + extra;
            return 1;
        }
        return 0;
    }
    if (kind == ZERO_VSIZE) { /* 选一节：按文件里的长度算，占的页数不变 */
        for (i = 0; i < nt->FileHeader.NumberOfSections; i++)
            if (sec[i].SizeOfRawData && (sec[i].SizeOfRawData + 0xfff) / 0x1000 == (sec[i].Misc.VirtualSize + 0xfff) / 0x1000) { sec[i].Misc.VirtualSize = 0; return 1; }
        return 0;
    }
    if (kind == ODD_IMAGE_SIZE) {
        if (!(last->Misc.VirtualSize & 0xfff)) return 0;
        nt->OptionalHeader.SizeOfImage = last->VirtualAddress + last->Misc.VirtualSize;
    }
    if (kind == SECTION_GAP) { /* 最后一节往后挪一页 */
        for (i = 0; i < IMAGE_NUMBEROF_DIRECTORY_ENTRIES; i++)
            if (nt->OptionalHeader.DataDirectory[i].VirtualAddress >= last->VirtualAddress) nt->OptionalHeader.DataDirectory[i].VirtualAddress += 0x1000;
        last->VirtualAddress += 0x1000; nt->OptionalHeader.SizeOfImage += 0x1000;
    }
    return 1;
}

static void q_image_kind(const char *id, int kind)
{
    char *self = (char *)GetModuleHandleW(NULL), *p = NULL; WCHAR me[MAX_PATH], path[MAX_PATH * 3]; HANDLE f, h = NULL; SIZE_T n = 0; NTS s, m = 0;
    DWORD got = 0, size; BYTE *file; void *hold = NULL; IMAGE_NT_HEADERS *nt; ULONG_PTR base;

    GetModuleFileNameW(NULL, me, MAX_PATH);
    f = CreateFileW(me, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return;
    size = GetFileSize(f, NULL); file = malloc(size);
    if (!file || !ReadFile(f, file, size, &got, NULL) || got != size) { CloseHandle(f); free(file); return; }
    CloseHandle(f);
    if (!edit_image(file, kind)) { SAY(id, "做不出这种文件"); free(file); return; }
    base = ((IMAGE_NT_HEADERS *)(file + ((IMAGE_DOS_HEADER *)file)->e_lfanew))->OptionalHeader.ImageBase;
    swprintf(path, MAX_PATH * 3, L"%ls\\kind%d.exe", dir, kind);
    f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_NEW, 0, NULL);
    if (f != INVALID_HANDLE_VALUE) { WriteFile(f, file, size, &got, NULL); CloseHandle(f); }
    free(file);
    if (kind != FREE_BASE) hold = VirtualAlloc((void *)base, 0x10000, MEM_RESERVE, PAGE_NOACCESS); /* 失败说明已经有东西占着，一样 */
    f = CreateFileW(path, GENERIC_READ | GENERIC_EXECUTE, FILE_SHARE_READ | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) goto out;
    s = pNtCreateSection(&h, SECTION_MAP_READ | SECTION_MAP_EXECUTE | SECTION_QUERY, NULL, NULL, PAGE_EXECUTE_READ, SEC_IMAGE, f);
    CloseHandle(f);
    if (s) { SAY(id, "create=%08lX", (unsigned long)s); goto out; }
    m = pNtMapViewOfSection(h, CUR, (void **)&p, 0, 0, NULL, &n, 1, 0, PAGE_READONLY);
    if (m >= 0 && p) {
        nt = (IMAGE_NT_HEADERS *)(p + ((IMAGE_DOS_HEADER *)p)->e_lfanew);
        SAY(id, "create=00000000 map=%08lX at_preferred=%d header_here=%d pointer_here=%d", (unsigned long)m, (ULONG_PTR)p == base,
            nt->OptionalHeader.ImageBase == (ULONG_PTR)p, *(char **)(p + ((char *)&anchor - self)) == p + ((char *)&anchor - self));
        pNtUnmapViewOfSection(CUR, p);
    } else SAY(id, "create=00000000 map=%08lX", (unsigned long)m);
    pNtClose(h);
out:
    if (hold) VirtualFree(hold, 0, MEM_RELEASE);
    DeleteFileW(path);
}

static void q_image_kinds(void)
{
    q_image_kind("NtMapViewOfSection/image_no_dynamicbase", NO_FLAG);
    q_image_kind("NtMapViewOfSection/image_no_dynamicbase_no_relocs", NO_FLAG_STRIPPED);
    q_image_kind("NtMapViewOfSection/image_no_dynamicbase_base_is_free", FREE_BASE);
    q_image_kind("NtMapViewOfSection/image_dynamicbase_no_relocs", FLAG_STRIPPED);
    q_image_kind("NtMapViewOfSection/image_reloc_table_ends_with_empty_block", ZERO_BLOCK);
    q_image_kind("NtMapViewOfSection/image_reloc_table_plus_4_zero_bytes", TAIL_4);
    q_image_kind("NtMapViewOfSection/image_reloc_table_plus_12_zero_bytes", TAIL_12);
    q_image_kind("NtMapViewOfSection/image_reloc_table_plus_16_zero_bytes", TAIL_16);
    q_image_kind("NtMapViewOfSection/image_reloc_table_ends_with_8_bytes_too_long", TAIL_8_LONG);
    q_image_kind("NtMapViewOfSection/image_reloc_first_type_unknown", BAD_TYPE_FIRST);
    q_image_kind("NtMapViewOfSection/image_reloc_last_type_unknown", BAD_TYPE_LAST);
    q_image_kind("NtMapViewOfSection/image_reloc_directory_empty", EMPTY_DIR);
    q_image_kind("NtMapViewOfSection/image_section_virtual_size_zero", ZERO_VSIZE);
    q_image_kind("NtMapViewOfSection/image_size_not_aligned", ODD_IMAGE_SIZE);
    q_image_kind("NtCreateSection/image_gap_between_sections", SECTION_GAP);
}

static void q_file(void)
{
    HANDLE h; IOSB io; NTS s; USTR u; OATTR o; WCHAR path[MAX_PATH * 3]; BYTE buf[256]; LARGE_INTEGER off;

    file("NtCreateFile/open_missing", L"\\a.txt", GENERIC_READ, FILE_OPEN_, 0);
    file("NtCreateFile/create", L"\\a.txt", GENERIC_WRITE, FILE_CREATE_, 0);
    file("NtCreateFile/create_again", L"\\a.txt", GENERIC_WRITE, FILE_CREATE_, 0);
    file("NtCreateFile/open_other_case", L"\\A.TXT", GENERIC_READ, FILE_OPEN_, 0);
    file("NtCreateFile/open_if", L"\\a.txt", GENERIC_READ, FILE_OPEN_IF_, 0);
    file("NtCreateFile/overwrite", L"\\a.txt", GENERIC_WRITE, FILE_OVERWRITE_, 0);
    file("NtCreateFile/supersede", L"\\a.txt", GENERIC_WRITE | DELETE, FILE_SUPERSEDE_, 0);
    file("NtCreateFile/missing_folder", L"\\none\\a.txt", GENERIC_WRITE, FILE_CREATE_, 0);
    file("NtCreateFile/file_as_folder", L"\\a.txt\\b", GENERIC_READ, FILE_OPEN_, 0);
    file("NtCreateFile/open_file_as_directory", L"\\a.txt", GENERIC_READ, FILE_OPEN_, FILE_DIRECTORY);
    file("NtCreateFile/open_directory_as_file", L"", GENERIC_READ, FILE_OPEN_, FILE_NON_DIRECTORY);
    file("NtCreateFile/star_in_name", L"\\a*.txt", GENERIC_WRITE, FILE_CREATE_, 0);
    file("NtCreateFile/forward_slash", L"/a.txt", GENERIC_READ, FILE_OPEN_, 0);
    file("NtCreateFile/empty_component", L"\\\\a.txt", GENERIC_READ, FILE_OPEN_, 0);
    file("NtCreateFile/bad_disposition", L"\\a.txt", GENERIC_READ, 6, 0);

    s = create(L"\\a.txt", GENERIC_WRITE, FILE_OPEN_, 0, &h, &io);
    if (!s) {
        s = pNtWriteFile(h, NULL, NULL, NULL, &io, "hello", 5, NULL, NULL);
        SAY("NtWriteFile/five", "%08lX iosb=%08lX info=%llx", (unsigned long)s, (unsigned long)io.u.Status, HEX(io.Information));
        s = pNtWriteFile(h, NULL, NULL, NULL, &io, "", 0, NULL, NULL);
        SAY("NtWriteFile/zero", "%08lX info=%llx", (unsigned long)s, HEX(io.Information));
        off.QuadPart = -5; st("NtWriteFile/negative_offset", pNtWriteFile(h, NULL, NULL, NULL, &io, "x", 1, &off, NULL));
        st("NtWriteFile/null_buffer", pNtWriteFile(h, NULL, NULL, NULL, &io, NULL, 1, NULL, NULL));
        st("NtWriteFile/null_iosb", pNtWriteFile(h, NULL, NULL, NULL, NULL, "x", 1, NULL, NULL));
        st("NtQueryVolumeInformationFile/short_buffer", pNtQueryVolumeInformationFile(h, &io, buf, 4, 4));
        st("NtQueryVolumeInformationFile/bad_class", pNtQueryVolumeInformationFile(h, &io, buf, sizeof(buf), 99));
        s = pNtQueryVolumeInformationFile(h, &io, buf, sizeof(buf), 4); /* FileFsDeviceInformation */
        SAY("NtQueryVolumeInformationFile/device", "%08lX info=%llx type=%lx", (unsigned long)s, HEX(io.Information), *(ULONG *)buf);
        pNtClose(h);
    }
    if (!create(L"\\a.txt", GENERIC_READ, FILE_OPEN_, 0, &h, &io)) {
        st("NtWriteFile/readonly_handle", pNtWriteFile(h, NULL, NULL, NULL, &io, "x", 1, NULL, NULL));
        pNtClose(h);
    }
    st("NtWriteFile/closed_handle", pNtWriteFile(h, NULL, NULL, NULL, &io, "x", 1, NULL, NULL));

    swprintf(path, MAX_PATH * 3, L"\\??\\%ls\\a.txt", dir); ustr(&u, path); oattr(&o, NULL, &u);
    st("NtQueryAttributesFile/ok", pNtQueryAttributesFile(&o, buf));
    st("NtOpenFile/ok", s = pNtOpenFile(&h, GENERIC_READ | SYNCHRONIZE, &o, &io, 7, FILE_SYNC)); if (!s) pNtClose(h);
    swprintf(path, MAX_PATH * 3, L"\\??\\%ls\\b.txt", dir); ustr(&u, path);
    st("NtQueryAttributesFile/missing", pNtQueryAttributesFile(&o, buf));
    st("NtOpenFile/missing", pNtOpenFile(&h, GENERIC_READ | SYNCHRONIZE, &o, &io, 7, FILE_SYNC));
    ustr(&u, L"a.txt");
    st("NtOpenFile/relative_without_root", pNtOpenFile(&h, GENERIC_READ | SYNCHRONIZE, &o, &io, 7, FILE_SYNC));
    st("NtQueryAttributesFile/relative_without_root", pNtQueryAttributesFile(&o, buf));
    { WCHAR c = L'Z'; DWORD used = GetLogicalDrives(); while (c > L'D' && (used >> (c - L'A') & 1)) c--; swprintf(path, MAX_PATH * 3, L"\\??\\%lc:\\nothing", c); }
    ustr(&u, path); st("NtOpenFile/missing_drive", pNtOpenFile(&h, GENERIC_READ | SYNCHRONIZE, &o, &io, 7, FILE_SYNC));
    o.Length = 4; st("NtOpenFile/bad_attributes_length", pNtOpenFile(&h, GENERIC_READ | SYNCHRONIZE, &o, &io, 7, FILE_SYNC));
    swprintf(path, MAX_PATH * 3, L"%ls\\a.txt", dir); DeleteFileW(path);
}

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
    need = 0; s = pNtQueryValueKey(k, &u, 2, buf, 12, &need);
    SAY("NtQueryValueKey/header_only", "%08lX need=%lx", (unsigned long)s, need);
    need = 0; s = pNtQueryValueKey(k, &u, 2, buf, 4, &need);
    SAY("NtQueryValueKey/too_small", "%08lX need=%lx", (unsigned long)s, need);
    st("NtQueryValueKey/bad_class", pNtQueryValueKey(k, &u, 99, buf, sizeof(buf), &need));
    st("NtSetValueKey/empty", pNtSetValueKey(k, &u, 0, REG_SZ, NULL, 0));
    need = 0; s = pNtQueryValueKey(k, &u, 2, buf, sizeof(buf), &need);
    SAY("NtQueryValueKey/empty", "%08lX need=%lx type=%lx len=%lx", (unsigned long)s, need, ((ULONG *)buf)[1], ((ULONG *)buf)[2]);
    if (!pNtDeleteKey(k)) st("NtSetValueKey/deleted_key", pNtSetValueKey(k, &u, 0, REG_DWORD, &v, sizeof(v)));
    pNtClose(k);
    RegCloseKey(root);
}

static void q_info(void)
{
    BYTE buf[1024]; ULONG need; NTS s; HANDLE tok; LARGE_INTEGER a, b;

    need = 0; s = pNtQueryInformationProcess(CUR, 0, buf, 6 * sizeof(void *), &need);
    SAY("NtQueryInformationProcess/basic", "%08lX need=%lx", (unsigned long)s, need);
    need = 0; s = pNtQueryInformationProcess(CUR, 0, buf, 4, &need);
    SAY("NtQueryInformationProcess/basic_short", "%08lX", (unsigned long)s);
    s = pNtQueryInformationProcess(CUR, 0, buf, 6 * sizeof(void *) + 8, &need);
    SAY("NtQueryInformationProcess/basic_long", "%08lX", (unsigned long)s);
    st("NtQueryInformationProcess/bad_class", pNtQueryInformationProcess(CUR, 0x7fff, buf, 8, &need));
    st("NtQueryInformationProcess/bad_handle", pNtQueryInformationProcess((HANDLE)(ULONG_PTR)0x7ffffff0, 0, buf, 6 * sizeof(void *), &need));

    /* 公开的 SYSTEM_BASIC_INFORMATION：24 字节保留、4 个指针保留，然后是处理器个数；保留的部分不看 */
    need = 0; s = pNtQuerySystemInformation(0, buf, sizeof(void *) == 8 ? 64 : 44, &need);
    { SYSTEM_INFO si; GetSystemInfo(&si);
      SAY("NtQuerySystemInformation/basic", "%08lX need=%lx processors_match=%d", (unsigned long)s, need, buf[24 + 4 * sizeof(void *)] == (BYTE)si.dwNumberOfProcessors); }
    need = 0; s = pNtQuerySystemInformation(0, buf, 4, &need);
    SAY("NtQuerySystemInformation/basic_short", "%08lX need=%lx", (unsigned long)s, need);
    st("NtQuerySystemInformation/bad_class", pNtQuerySystemInformation(0x7fff, buf, 64, &need));

    if (OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &tok)) {
        need = 0; s = pNtQueryInformationToken(tok, 1, NULL, 0, &need); /* TokenUser */
        SAY("NtQueryInformationToken/user_no_buffer", "%08lX needs_more=%d", (unsigned long)s, need > 0);
        st("NtQueryInformationToken/user", pNtQueryInformationToken(tok, 1, buf, sizeof(buf), &need));
        st("NtQueryInformationToken/bad_class", pNtQueryInformationToken(tok, 0x7fff, buf, sizeof(buf), &need));
        st("NtQueryInformationToken/null_need", pNtQueryInformationToken(tok, 1, buf, sizeof(buf), NULL));
        CloseHandle(tok);
    }
    s = pNtQuerySystemTime(&a); Sleep(20); pNtQuerySystemTime(&b);
    SAY("NtQuerySystemTime/moves_forward", "%08lX %d", (unsigned long)s, b.QuadPart > a.QuadPart && b.QuadPart - a.QuadPart < 100000000);
    st("NtQuerySystemTime/null", pNtQuerySystemTime(NULL));
}

int main(void)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll"); WCHAR tmp[MAX_PATH]; int missing = 0;
#define GET(f) do { p##f = (void *)GetProcAddress(nt, #f); if (!p##f) { fprintf(stderr, "没有 %s\n", #f); missing = 1; } } while (0)
    GET(NtClose); GET(NtAllocateVirtualMemory); GET(NtFreeVirtualMemory); GET(NtProtectVirtualMemory); GET(NtQueryVirtualMemory);
    GET(NtCreateSection); GET(NtMapViewOfSection); GET(NtUnmapViewOfSection); GET(NtCreateFile); GET(NtOpenFile); GET(NtWriteFile);
    GET(NtQueryAttributesFile); GET(NtQueryVolumeInformationFile); GET(NtCreateKey); GET(NtOpenKey); GET(NtSetValueKey); GET(NtQueryValueKey);
    GET(NtDeleteKey); GET(NtQueryInformationProcess); GET(NtQueryInformationToken); GET(NtQuerySystemInformation); GET(NtQuerySystemTime);
    if (missing) return 2;
    setvbuf(stdout, NULL, _IONBF, 0); /* 中途崩溃时前面的答案也留得住 */
    GetTempPathW(MAX_PATH, tmp);
    swprintf(dir, MAX_PATH * 2, L"%lskeainie-answers-%lu", tmp, GetCurrentProcessId());
    if (!CreateDirectoryW(dir, NULL)) { fprintf(stderr, "建不了临时文件夹\n"); return 2; }
    q_close(); q_memory(); q_section(); q_image(); q_image_copy(); q_image_kinds(); q_file(); q_registry(); q_info();
    RemoveDirectoryW(dir);
    printf("END\tok\n");
    return 0;
}
