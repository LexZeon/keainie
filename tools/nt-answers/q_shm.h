/* SPDX-License-Identifier: MIT
 * 题稿是 Codex 写的（桥上 T-277，ADR 0244 收进来）。整卷的共享文件题。每例在 probe 自建的 dir 下新建一个文件。
 * 长度单位为字节，十进制。标记字节以十六进制输出。题目只比可见性，不推断断电后能否保留。
 * 接口照公开文档 NtCreateSection、NtMapViewOfSection、FILE_STANDARD_INFORMATION (5)、
 * FILE_END_OF_FILE_INFORMATION (20)、ZwFlushVirtualMemory（用户态名 NtFlushVirtualMemory）。
 * 借用 q_section.h 的 make_section。子进程只收 shmchild <完整路径>，不继承句柄，不往答卷写行。 */

enum { shm_length = 32768, shm_at = 0x1234, shm_first = 0x39, shm_second = 0x6c };
static const char shm_seed[] = "keainie-shm-277";

static HANDLE shm_open(const WCHAR *path, DWORD action)
{
    return CreateFileW(path, GENERIC_READ | GENERIC_WRITE, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
                       NULL, action, FILE_ATTRIBUTE_NORMAL, NULL);
}

/* 新建失败不能删同名文件。写入失败只清理本次创建的文件。 */
static HANDLE shm_new(WCHAR *path, const WCHAR *leaf, DWORD n)
{
    HANDLE f; DWORD wrote = 0; char bytes[shm_length] = { 0 };
    int k = swprintf(path, MAX_PATH * 3, L"%ls\\%ls", dir, leaf);
    if (k <= 0 || k >= MAX_PATH * 3 || n > sizeof(bytes)) return INVALID_HANDLE_VALUE;
    f = shm_open(path, CREATE_NEW);
    if (f == INVALID_HANDLE_VALUE) return f;
    memcpy(bytes, shm_seed, sizeof(shm_seed));
    if (WriteFile(f, bytes, n, &wrote, NULL) && wrote == n) return f;
    CloseHandle(f); DeleteFileW(path);
    return INVALID_HANDLE_VALUE;
}

/* 第 5 类里第二个 64 位数是文件尾。查询没有给出完整字段时用 -1，旁边另列查询状态。 */
static NTS shm_eof(HANDLE f, LONGLONG *eof)
{
    LONGLONG fields[3] = { 0, -1, 0 }; IOSB io; NTS s;
    io.Information = 0;
    s = pNtQueryInformationFile(f, &io, fields, sizeof(fields), 5);
    *eof = !s && io.Information >= 16 ? fields[1] : -1;
    return s;
}

/* 建段前后各查一次。中间不映射、不关段、不碰文件尾。 */
static void shm_grow(const char *id, const WCHAR *leaf, LONGLONG maximum)
{
    WCHAR path[MAX_PATH * 3]; HANDLE f = shm_new(path, leaf, 13), section = NULL;
    NTS before, after, s; LONGLONG old, now;
    if (f == INVALID_HANDLE_VALUE) { SAY(id, "setup=file"); return; }
    before = shm_eof(f, &old);
    s = make_section(&section, SECTION_MAP_READ | SECTION_MAP_WRITE, maximum, PAGE_READWRITE, SEC_COMMIT, f);
    after = shm_eof(f, &now);
    SAY(id, "%08lX max=%lld q0=%08lX before=%lld q1=%08lX after=%lld",
        CODE(s), maximum, CODE(before), old, CODE(after), now);
    if (s >= 0 && section) pNtClose(section);
    CloseHandle(f); DeleteFileW(path);
}

typedef struct { HANDLE section; void *base; } shm_view;

static void shm_release(shm_view *v)
{
    if (v->base) pNtUnmapViewOfSection(CUR, v->base);
    if (v->section) pNtClose(v->section);
}

/* 每个句柄单独建一个无名段。不把不足 32 KiB 的视图交给调用者。 */
static int shm_map(HANDLE f, shm_view *v, NTS *status)
{
    SIZE_T n = shm_length; void *at = NULL;
    v->base = NULL;
    *status = make_section(&v->section, SECTION_MAP_READ | SECTION_MAP_WRITE,
                           shm_length, PAGE_READWRITE, SEC_COMMIT, f);
    if (*status < 0 || !v->section) return 1;
    *status = pNtMapViewOfSection(v->section, CUR, &at, 0, 0, NULL, &n, 2, 0, PAGE_READWRITE);
    if (*status >= 0) v->base = at;
    if (!v->base || n < shm_length) { shm_release(v); return 2; }
    return 0;
}

/* 两题用不同文件。第 20 类调用后只查句柄，不再读写视图，交由外层解映射。 */
static void shm_resize(const char *id, HANDLE f, LONGLONG target)
{
    LONGLONG old, now; NTS before, after, s; LARGE_INTEGER end; IOSB io;
    before = shm_eof(f, &old);
    end.QuadPart = target;
    io.u.Status = (NTS)0xa5a5a5a5; io.Information = 0xa5a5;
    s = pNtSetInformationFile(f, &io, &end, sizeof(end), 20);
    after = shm_eof(f, &now);
    SAY(id, "%08lX io=%08lX info=%llx target=%lld q0=%08lX before=%lld q1=%08lX after=%lld",
        CODE(s), CODE(io.u.Status), HEX(io.Information), target, CODE(before), old, CODE(after), now);
}

static void shm_pair(const char *id, const WCHAR *path, volatile BYTE *a)
{
    HANDLE f = shm_open(path, OPEN_EXISTING); shm_view second; int stage; NTS s;
    if (f == INVALID_HANDLE_VALUE) { SAY(id, "setup=open2"); return; }
    stage = shm_map(f, &second, &s);
    if (stage) SAY(id, "setup=view2 stage=%d status=%08lX", stage, CODE(s));
    else {
        volatile BYTE *b = (volatile BYTE *)second.base; BYTE ab, ba;
        a[shm_at] = shm_first; ab = b[shm_at];
        b[shm_at] = shm_second; ba = a[shm_at];
        SAY(id, "write_a=%02X read_b=%02X write_b=%02X read_a=%02X",
            (unsigned)shm_first, (unsigned)ab, (unsigned)shm_second, (unsigned)ba);
        shm_release(&second);
    }
    CloseHandle(f);
}

/* child 入口早于 dir 初始化。只接受同一临时目录、问卷目录名和固定叶名，另外核对文件头和长度。 */
static int shm_child_path(const WCHAR *path)
{
    WCHAR tmp[MAX_PATH]; const WCHAR *p; DWORD n = GetTempPathW(MAX_PATH, tmp);
    const WCHAR *prefix = L"keainie-answers-";
    if (!path || !n || n >= MAX_PATH || wcsncmp(path, tmp, n)) return 0;
    p = path + n;
    if (wcsncmp(p, prefix, wcslen(prefix))) return 0;
    p += wcslen(prefix);
    if (*p < L'0' || *p > L'9') return 0;
    while (*p >= L'0' && *p <= L'9') ++p;
    return !wcscmp(p, L"\\shm-child.dat");
}

static int shm_child(const WCHAR *path)
{
    HANDLE f; shm_view v; NTS s; LONGLONG n; DWORD got = 0; char tag[sizeof(shm_seed)]; int rc = 0x7102;
    if (!shm_child_path(path)) return 0x7100;
    f = shm_open(path, OPEN_EXISTING);
    if (f == INVALID_HANDLE_VALUE) return 0x7101;
    if (!shm_eof(f, &n) && n == shm_length &&
        ReadFile(f, tag, sizeof(tag), &got, NULL) && got == sizeof(tag) && !memcmp(tag, shm_seed, sizeof(tag))) {
        int stage = shm_map(f, &v, &s);
        if (stage) rc = 0x7102 + stage;
        else {
            volatile BYTE *b = (volatile BYTE *)v.base;
            rc = 0x27700 | b[shm_at]; /* 低 8 位是实际看到的字节，不假定看到了父进程的写入。 */
            b[shm_at] = shm_second;
            shm_release(&v);
        }
    }
    CloseHandle(f);
    return rc;
}

/* 父视图一直保留。父写、子映射并读写、子退出、父再读。子不等父，父最多等 10 秒。 */
static void shm_process(const char *id, const WCHAR *path, volatile BYTE *a)
{
    WCHAR exe[MAX_PATH * 2], line[MAX_PATH * 6]; STARTUPINFOW si; PROCESS_INFORMATION pi;
    DWORD n, w, code; int k;
    n = GetModuleFileNameW(NULL, exe, MAX_PATH * 2);
    if (!n || n >= MAX_PATH * 2) { SAY(id, "setup=exe"); return; }
    k = swprintf(line, MAX_PATH * 6, L"\"%ls\" shmchild \"%ls\"", exe, path);
    if (k <= 0 || k >= MAX_PATH * 6) { SAY(id, "setup=command"); return; }
    memset(&si, 0, sizeof(si)); si.cb = sizeof(si);
    a[shm_at] = shm_first;
    if (!CreateProcessW(exe, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        SAY(id, "setup=child"); return;
    }
    CloseHandle(pi.hThread);
    w = WaitForSingleObject(pi.hProcess, 10000);
    if (w == WAIT_TIMEOUT) SAY(id, "timeout");
    else if (w != WAIT_OBJECT_0 || !GetExitCodeProcess(pi.hProcess, &code)) SAY(id, "wait_failed");
    else if ((code & ~0xffUL) != 0x27700) SAY(id, "child_exit=%08lX", (unsigned long)code);
    else SAY(id, "write_parent=%02X read_child=%02X write_child=%02X read_parent=%02X",
             (unsigned)shm_first, (unsigned)(code & 255), (unsigned)shm_second, (unsigned)a[shm_at]);
    CloseHandle(pi.hProcess);
}

static void shm_read(const char *id, HANDLE f)
{
    BYTE b = 0; LARGE_INTEGER at; IOSB io; NTS s;
    if (f == INVALID_HANDLE_VALUE) { SAY(id, "setup=open2"); return; }
    at.QuadPart = shm_at;
    io.u.Status = (NTS)0xa5a5a5a5; io.Information = 0xa5a5;
    s = pNtReadFile(f, NULL, NULL, NULL, &io, &b, 1, &at, NULL);
    if (!s && io.Information == 1)
        SAY(id, "%08lX io=%08lX info=%llx wrote=%02X read=%02X",
            CODE(s), CODE(io.u.Status), HEX(io.Information), (unsigned)shm_first, (unsigned)b);
    else SAY(id, "%08lX io=%08lX info=%llx read=none", CODE(s), CODE(io.u.Status), HEX(io.Information));
}

/* 同步文件，另一个句柄，两次显式给同一偏移。刷新用地址副本，解映射仍用返回的原始视图。 */
static void shm_flush(const char *id, const WCHAR *path, void *base)
{
    HANDLE f = shm_open(path, OPEN_EXISTING);
    NTS (NTAPI *shm_flush_proc)(HANDLE, void **, SIZE_T *, IOSB *) =
        (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtFlushVirtualMemory");
    void *addr = base; SIZE_T size = shm_length; IOSB io; NTS s;
    ((volatile BYTE *)base)[shm_at] = shm_first;
    shm_read("NtReadFile/shm_before_flush", f);
    if (!shm_flush_proc) {
        SAY(id, "missing");
        SAY("NtReadFile/shm_after_flush", "skipped=missing_flush");
    } else {
        io.u.Status = (NTS)0xa5a5a5a5; io.Information = 0xa5a5;
        s = shm_flush_proc(CUR, &addr, &size, &io);
        SAY(id, "%08lX io=%08lX info=%llx same_base=%d size=%llu",
            CODE(s), CODE(io.u.Status), HEX(io.Information), addr == base, HEX(size));
        shm_read("NtReadFile/shm_after_flush", f);
    }
    if (f != INVALID_HANDLE_VALUE) CloseHandle(f);
}

enum shm_case { shm_cut, shm_extend, shm_two, shm_cross, shm_io };

static void shm_mapped(const char *id, const WCHAR *leaf, enum shm_case which)
{
    WCHAR path[MAX_PATH * 3]; HANDLE f = shm_new(path, leaf, shm_length);
    shm_view v; NTS s = 0; int stage = 0;
    if (f != INVALID_HANDLE_VALUE) stage = shm_map(f, &v, &s);
    if (f == INVALID_HANDLE_VALUE || stage) {
        if (which == shm_io) SAY("NtReadFile/shm_before_flush", "skipped=no_view");
        if (f == INVALID_HANDLE_VALUE) SAY(id, "setup=file");
        else SAY(id, "setup=view1 stage=%d status=%08lX", stage, CODE(s));
        if (which == shm_io) SAY("NtReadFile/shm_after_flush", "skipped=no_view");
    } else {
        switch (which) {
        case shm_cut:    shm_resize(id, f, shm_length / 2); break;
        case shm_extend: shm_resize(id, f, shm_length * 2); break;
        case shm_two:    shm_pair(id, path, (volatile BYTE *)v.base); break;
        case shm_cross:  shm_process(id, path, (volatile BYTE *)v.base); break;
        case shm_io:     shm_flush(id, path, v.base); break;
        }
        shm_release(&v);
    }
    if (f != INVALID_HANDLE_VALUE) { CloseHandle(f); DeleteFileW(path); }
}

static void q_shm(void)
{
    shm_grow("NtCreateSection/shm_short_aligned", L"shm-grow.dat", shm_length);
    shm_grow("NtCreateSection/shm_short_unaligned", L"shm-grow-plus.dat", shm_length + 1);
    shm_mapped("NtSetInformationFile/shm_mapped_shrink", L"shm-cut.dat", shm_cut);
    shm_mapped("NtSetInformationFile/shm_mapped_extend", L"shm-extend.dat", shm_extend);
    shm_mapped("NtMapViewOfSection/shm_two_handles", L"shm-pair.dat", shm_two);
    shm_mapped("NtMapViewOfSection/shm_two_processes", L"shm-child.dat", shm_cross);
    shm_mapped("NtFlushVirtualMemory/shm_file", L"shm-flush.dat", shm_io);
}
