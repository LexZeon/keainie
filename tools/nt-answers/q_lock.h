/* SPDX-License-Identifier: MIT
 * 锁文件的一段（ADR 0242，SQLite 在底座上停在这里）：NtLockFile、NtUnlockFile，锁住的地方别的句柄读写答什么，关句柄放不放锁，
 * 两个进程之间；还有 SQLite 提交时要的写到盘上（NtFlushBuffersFile）。只在整卷里问，放在最后（建、删自己的 lock.dat）。
 * 文档「NtLockFile」「NtUnlockFile」（参数：句柄、事件、APC、APC 上下文、IOSB、起点、长度、键、立刻失败、独占）、
 * 「LockFileEx」「UnlockFileEx」（共享锁不许任何人写，连锁它的进程自己；独占锁只许锁它的读写；解锁要和锁的时候一样的范围）。
 * 都用「立刻失败」：SQLite 自己重试，不等；等的那种以后再问。0x40000000 附近是 SQLite 锁的地方（PENDING、RESERVED、SHARED 那几段）。 */

static NTS (NTAPI *pNtLockFile)(HANDLE, HANDLE, void *, void *, IOSB *, LARGE_INTEGER *, LARGE_INTEGER *, ULONG, BOOLEAN, BOOLEAN);
static NTS (NTAPI *pNtUnlockFile)(HANDLE, IOSB *, LARGE_INTEGER *, LARGE_INTEGER *, ULONG);
static NTS (NTAPI *pNtFlushBuffersFile)(HANDLE, IOSB *);

#define LK_AT 0x40000000LL

static int lk_load(void)
{
    pNtLockFile = (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtLockFile");
    pNtUnlockFile = (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtUnlockFile");
    pNtFlushBuffersFile = (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtFlushBuffersFile");
    return pNtLockFile && pNtUnlockFile && pNtFlushBuffersFile;
}

static NTS lk_lock(HANDLE h, LONGLONG at, LONGLONG len, ULONG key, BOOLEAN exclusive)
{
    IOSB io; LARGE_INTEGER o, l;
    o.QuadPart = at; l.QuadPart = len;
    return pNtLockFile(h, NULL, NULL, NULL, &io, &o, &l, key, TRUE, exclusive);
}
static NTS lk_unlock(HANDLE h, LONGLONG at, LONGLONG len, ULONG key)
{
    IOSB io; LARGE_INTEGER o, l;
    o.QuadPart = at; l.QuadPart = len;
    return pNtUnlockFile(h, &io, &o, &l, key);
}
static NTS lk_read(HANDLE h, LONGLONG at, ULONG n)
{
    IOSB io; LARGE_INTEGER o; char b[16];
    o.QuadPart = at;
    return pNtReadFile(h, NULL, NULL, NULL, &io, b, n, &o, NULL);
}
static NTS lk_write(HANDLE h, LONGLONG at, ULONG n)
{
    IOSB io; LARGE_INTEGER o;
    o.QuadPart = at;
    return pNtWriteFile(h, NULL, NULL, NULL, &io, "0123456789abcdef" + at, n, &o, NULL); /* 写回原来的字，文件不变 */
}
/* 锁一次，打状态和 IOSB（先填上记号，看动没动） */
static void lk_say(const char *id, HANDLE h, LONGLONG at, LONGLONG len, BOOLEAN exclusive)
{
    IOSB io; LARGE_INTEGER o, l; NTS s;
    o.QuadPart = at; l.QuadPart = len;
    io.u.Status = (NTS)0xa5a5a5a5; io.Information = 0xa5a5;
    s = pNtLockFile(h, NULL, NULL, NULL, &io, &o, &l, 0, TRUE, exclusive);
    SAY(id, "%08lX io=%08lX info=%llx", CODE(s), CODE(io.u.Status), HEX(io.Information));
}
static void lk_say_unlock(const char *id, HANDLE h, LONGLONG at, LONGLONG len)
{
    IOSB io; LARGE_INTEGER o, l; NTS s;
    o.QuadPart = at; l.QuadPart = len;
    io.u.Status = (NTS)0xa5a5a5a5; io.Information = 0xa5a5;
    s = pNtUnlockFile(h, &io, &o, &l, 0);
    SAY(id, "%08lX io=%08lX info=%llx", CODE(s), CODE(io.u.Status), HEX(io.Information));
}

/* 子进程（lockchild <做什么> <完整路径>）：自己开这个文件，做一件事，状态就是退出码。
 * 0 独占锁 LK_AT 一个字节，1 共享锁 LK_AT+2 起 510 个字节，2 读开头 4 个字节，3 写开头 4 个字节 */
static int lock_child(int what, const WCHAR *path)
{
    WCHAR text[MAX_PATH * 3]; USTR u; OATTR o; IOSB io; HANDLE h = NULL; NTS s;
    if (!lk_load()) return 0x7000;
    swprintf(text, MAX_PATH * 3, L"\\??\\%ls", path);
    ustr(&u, text); oattr(&o, NULL, &u);
    s = pNtCreateFile(&h, FILE_READ_DATA | FILE_WRITE_DATA | SYNCHRONIZE, &o, &io, NULL, 0, 7, FILE_OPEN_, FILE_SYNC, NULL, 0);
    if (s) return 0x7001;
    switch (what) {
    case 0: s = lk_lock(h, LK_AT, 1, 0, TRUE); break;
    case 1: s = lk_lock(h, LK_AT + 2, 510, 0, FALSE); break;
    case 2: s = lk_read(h, 0, 4); break;
    case 3: s = lk_write(h, 0, 4); break;
    default: s = 0x7002;
    }
    pNtClose(h);
    return (int)s;
}
/* 开子进程问一件事，打它的退出码；开不起来答 no_child */
static void lk_child(const char *id, int what)
{
    WCHAR exe[MAX_PATH], line[MAX_PATH * 4]; STARTUPINFOW si; PROCESS_INFORMATION pi; DWORD code = 0x7003;
    memset(&si, 0, sizeof(si)); si.cb = sizeof(si);
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    swprintf(line, MAX_PATH * 4, L"\"%ls\" lockchild %d \"%ls\\lock.dat\"", exe, what, dir);
    if (!CreateProcessW(NULL, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) { SAY(id, "no_child"); return; }
    CloseHandle(pi.hThread);
    if (WaitForSingleObject(pi.hProcess, 10000) == WAIT_OBJECT_0) GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    SAY(id, "%08lX", (unsigned long)code);
}

static void q_lock(void)
{
    HANDLE a, b, d = NULL, h;
    if (!lk_load()) return;
    fi_write(L"\\lock.dat", "0123456789abcdef");
    a = fi_open(L"\\lock.dat", FILE_READ_DATA | FILE_WRITE_DATA, 0);
    b = fi_open(L"\\lock.dat", FILE_READ_DATA | FILE_WRITE_DATA, 0);
    if (!a || !b) { SAY("NtLockFile/open", "failed"); return; }

    /* 独占：同一个句柄、另一个句柄、挨着的下一个字节、解开、再解 */
    lk_say("NtLockFile/exclusive", a, LK_AT, 1, TRUE);
    st("NtLockFile/exclusive_again_same_handle", lk_lock(a, LK_AT, 1, 0, TRUE));
    st("NtLockFile/shared_same_handle_over_exclusive", lk_lock(a, LK_AT, 1, 0, FALSE));
    lk_say("NtLockFile/exclusive_other_handle", b, LK_AT, 1, TRUE);
    st("NtLockFile/shared_other_handle_over_exclusive", lk_lock(b, LK_AT, 1, 0, FALSE));
    st("NtLockFile/next_byte_other_handle", lk_lock(b, LK_AT + 1, 1, 0, TRUE));
    lk_unlock(b, LK_AT + 1, 1, 0);
    st("NtUnlockFile/other_handle", lk_unlock(b, LK_AT, 1, 0));
    lk_say_unlock("NtUnlockFile/exclusive", a, LK_AT, 1);
    st("NtUnlockFile/again", lk_unlock(a, LK_AT, 1, 0));
    st("NtLockFile/exclusive_other_handle_after_unlock", lk_lock(b, LK_AT, 1, 0, TRUE));
    lk_unlock(b, LK_AT, 1, 0);

    /* 共享：两个句柄都锁、独占压在共享上、同一个句柄锁两次要解两次 */
    st("NtLockFile/shared", lk_lock(a, LK_AT + 2, 510, 0, FALSE));
    st("NtLockFile/shared_other_handle", lk_lock(b, LK_AT + 2, 510, 0, FALSE));
    st("NtLockFile/exclusive_over_both_shared", lk_lock(b, LK_AT + 10, 1, 0, TRUE));
    lk_unlock(b, LK_AT + 2, 510, 0);
    st("NtLockFile/exclusive_over_own_shared", lk_lock(a, LK_AT + 10, 1, 0, TRUE));
    lk_unlock(a, LK_AT + 10, 1, 0);
    st("NtLockFile/shared_twice_same_handle", lk_lock(a, LK_AT + 2, 510, 0, FALSE));
    st("NtUnlockFile/shared_first", lk_unlock(a, LK_AT + 2, 510, 0));
    st("NtLockFile/exclusive_other_handle_one_shared_left", lk_lock(b, LK_AT + 2, 1, 0, TRUE));
    lk_unlock(b, LK_AT + 2, 1, 0);
    st("NtUnlockFile/shared_second", lk_unlock(a, LK_AT + 2, 510, 0));
    st("NtUnlockFile/shared_third", lk_unlock(a, LK_AT + 2, 510, 0));

    /* 解锁的范围要一样 */
    lk_lock(a, LK_AT, 4, 0, TRUE);
    st("NtUnlockFile/part", lk_unlock(a, LK_AT, 2, 0));
    st("NtUnlockFile/bigger", lk_unlock(a, LK_AT, 8, 0));
    st("NtUnlockFile/later_start", lk_unlock(a, LK_AT + 1, 3, 0));
    st("NtUnlockFile/exact", lk_unlock(a, LK_AT, 4, 0));
    /* 一个锁里头的一段、横跨两个锁 */
    lk_lock(a, LK_AT, 2, 0, TRUE); lk_lock(a, LK_AT + 2, 2, 0, TRUE);
    st("NtUnlockFile/across_two", lk_unlock(a, LK_AT, 4, 0));
    lk_unlock(a, LK_AT, 2, 0); lk_unlock(a, LK_AT + 2, 2, 0);

    /* 键 */
    lk_lock(a, LK_AT, 1, 5, TRUE);
    st("NtUnlockFile/other_key", lk_unlock(a, LK_AT, 1, 6));
    st("NtUnlockFile/same_key", lk_unlock(a, LK_AT, 1, 5));
    lk_lock(a, LK_AT, 1, 5, TRUE);
    st("NtLockFile/other_key_same_handle", lk_lock(a, LK_AT, 1, 6, TRUE));
    lk_unlock(a, LK_AT, 1, 6); lk_unlock(a, LK_AT, 1, 5);

    /* 长度 0、很远、越界 */
    st("NtLockFile/zero_length", lk_lock(a, LK_AT, 0, 0, TRUE));
    st("NtLockFile/other_handle_over_zero_length", lk_lock(b, LK_AT, 1, 0, TRUE));
    lk_unlock(b, LK_AT, 1, 0);
    st("NtLockFile/zero_length_again_same_handle", lk_lock(a, LK_AT, 0, 0, TRUE));
    st("NtUnlockFile/zero_length", lk_unlock(a, LK_AT, 0, 0));
    st("NtUnlockFile/zero_length_second", lk_unlock(a, LK_AT, 0, 0));
    lk_unlock(a, LK_AT, 0, 0);
    st("NtLockFile/far", lk_lock(a, 0x7fffffff00000000LL, 1, 0, TRUE));
    st("NtUnlockFile/far", lk_unlock(a, 0x7fffffff00000000LL, 1, 0));
    st("NtLockFile/negative_offset", lk_lock(a, -16, 1, 0, TRUE));
    lk_unlock(a, -16, 1, 0);
    st("NtLockFile/wraps", lk_lock(a, 0x7ffffffffffffff0LL, 0x20, 0, TRUE));
    lk_unlock(a, 0x7ffffffffffffff0LL, 0x20, 0);

    /* 锁住的地方读写：独占的 */
    lk_lock(a, 0, 8, 0, TRUE);
    st("NtLockFile/read_other_handle_exclusive", lk_read(b, 0, 4));
    st("NtLockFile/write_other_handle_exclusive", lk_write(b, 0, 4));
    st("NtLockFile/read_own_exclusive", lk_read(a, 0, 4));
    st("NtLockFile/write_own_exclusive", lk_write(a, 0, 4));
    st("NtLockFile/read_other_handle_outside", lk_read(b, 8, 4));
    st("NtLockFile/read_other_handle_partly_locked", lk_read(b, 6, 4));
    lk_child("NtLockFile/other_process_read_exclusive", 2);
    lk_child("NtLockFile/other_process_write_exclusive", 3);
    lk_unlock(a, 0, 8, 0);
    /* 共享的 */
    lk_lock(a, 0, 8, 0, FALSE);
    st("NtLockFile/read_other_handle_shared", lk_read(b, 0, 4));
    st("NtLockFile/write_other_handle_shared", lk_write(b, 0, 4));
    st("NtLockFile/write_own_shared", lk_write(a, 0, 4));
    lk_child("NtLockFile/other_process_read_shared", 2);
    lk_child("NtLockFile/other_process_write_shared", 3);
    lk_unlock(a, 0, 8, 0);
    st("NtLockFile/write_other_handle_after_unlock", lk_write(b, 0, 4));

    /* 两个进程之间 */
    lk_lock(a, LK_AT, 1, 0, TRUE);
    lk_child("NtLockFile/other_process_exclusive", 0);
    lk_unlock(a, LK_AT, 1, 0);
    lk_child("NtLockFile/other_process_after_unlock", 0);
    lk_lock(a, LK_AT + 2, 510, 0, FALSE);
    lk_child("NtLockFile/other_process_shared_over_shared", 1);
    lk_unlock(a, LK_AT + 2, 510, 0);

    /* 复制的句柄是同一个文件对象：锁算同一个人的；关掉复制的锁还在；关掉最后一个放锁 */
    lk_lock(a, LK_AT, 1, 0, TRUE);
    if (!pNtDuplicateObject(CUR, a, CUR, &d, 0, 0, 2 /* DUPLICATE_SAME_ACCESS */)) {
        st("NtLockFile/duplicate_again", lk_lock(d, LK_AT, 1, 0, TRUE));
        st("NtUnlockFile/through_duplicate", lk_unlock(d, LK_AT, 1, 0));
        lk_lock(a, LK_AT, 1, 0, TRUE);
        pNtClose(d);
        st("NtLockFile/other_handle_after_duplicate_closed", lk_lock(b, LK_AT, 1, 0, TRUE));
    }
    pNtClose(a);
    st("NtLockFile/other_handle_after_owner_closed", lk_lock(b, LK_AT, 1, 0, TRUE));
    lk_unlock(b, LK_AT, 1, 0);

    /* 权限：只能读属性的、只读的、只写的 */
    h = fi_open(L"\\lock.dat", FILE_READ_ATTRIBUTES, 0);
    st("NtLockFile/without_data_access", h ? lk_lock(h, LK_AT, 1, 0, TRUE) : 0x7004);
    if (h) pNtClose(h);
    h = fi_open(L"\\lock.dat", FILE_READ_DATA, 0);
    st("NtLockFile/read_only_handle_exclusive", h ? lk_lock(h, LK_AT, 1, 0, TRUE) : 0x7004);
    if (h) { lk_unlock(h, LK_AT, 1, 0); pNtClose(h); }
    h = fi_open(L"\\lock.dat", FILE_WRITE_DATA, 0);
    st("NtLockFile/write_only_handle_shared", h ? lk_lock(h, LK_AT, 1, 0, FALSE) : 0x7004);
    if (h) { lk_unlock(h, LK_AT, 1, 0); pNtClose(h); }

    /* IO_STATUS_BLOCK 给 NULL（Wine 的 kernelbase 的 LockFile 这样调，底座照它；真 Windows 答什么） */
    {
        LARGE_INTEGER o, l; o.QuadPart = LK_AT; l.QuadPart = 1;
        st("NtLockFile/null_iosb", pNtLockFile(b, NULL, NULL, NULL, NULL, &o, &l, 0, TRUE, TRUE));
        st("NtUnlockFile/null_iosb", pNtUnlockFile(b, NULL, &o, &l, 0));
        lk_unlock(b, LK_AT, 1, 0);
    }
    lk_say_unlock("NtUnlockFile/not_locked_iosb", b, LK_AT + 100, 1);

    /* 写到盘上（SQLite 提交时的 FlushFileBuffers）：文档「NtFlushBuffersFile」「FlushFileBuffers」（要能写的句柄） */
    {
        IOSB io; NTS f;
        io.u.Status = (NTS)0xa5a5a5a5; io.Information = 0xa5a5;
        f = pNtFlushBuffersFile(b, &io);
        SAY("NtFlushBuffersFile/file", "%08lX io=%08lX info=%llx", CODE(f), CODE(io.u.Status), HEX(io.Information));
        st("NtFlushBuffersFile/null_iosb", pNtFlushBuffersFile(b, NULL));
        h = fi_open(L"\\lock.dat", FILE_READ_DATA, 0);
        st("NtFlushBuffersFile/read_only", h ? pNtFlushBuffersFile(h, &io) : 0x7004);
        if (h) pNtClose(h);
        h = fi_open(L"\\lock.dat", FILE_APPEND_DATA, 0);
        st("NtFlushBuffersFile/append_only", h ? pNtFlushBuffersFile(h, &io) : 0x7004);
        if (h) pNtClose(h);
        h = fi_open(L"", FILE_LIST_DIRECTORY, FILE_DIRECTORY);
        st("NtFlushBuffersFile/folder", h ? pNtFlushBuffersFile(h, &io) : 0x7004);
        if (h) pNtClose(h);
    }

    pNtClose(b);
    fi_remove(L"\\lock.dat");
}
