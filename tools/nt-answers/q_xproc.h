/* SPDX-License-Identifier: MIT
 * 别的进程拿着的东西，那个进程被强行结束以后放不放（ADR 0244，几个底座进程共用的表要不要替死掉的进程收尾；顾问的意见）。
 * 子进程（probe.exe killchild <几号> <路径>）自己打开文件，做一件事，再建一个「<路径>.ready」报到（不用有名字的事件：
 * 底座还没有几个进程共用的有名字的对象，这组题问的不是它），然后一直等着；父进程趁它活着试一次，
 * TerminateProcess 结束它、等它真的没了，再试一次。0 号：独占锁 LK_AT 一个字节；1 号：不许共享地打开（共享方式 0）；
 * 2 号：建 section、映射一个视图；3 号：只许别人读地打开（q_share.h 用，ADR 0245）。文档「TerminateProcess」「NtLockFile」「NtCreateFile」（共享方式）「NtSetInformationFile」。
 * 只在整卷里问，放在 q_eof 后面（每道题自己建、删一个文件）。不打时间、句柄、路径。 */

#define XP_WAIT 10000

static int xproc_child(int what, const WCHAR *path)
{
    WCHAR nt[MAX_PATH * 3], mark[MAX_PATH * 3]; USTR u; OATTR o; IOSB io; HANDLE f = NULL, sec = NULL, done;
    void *at = NULL; SIZE_T n = 0; NTS s;
    if (!lk_load() || wcslen(path) >= MAX_PATH * 2) return 0x7200;
    swprintf(nt, MAX_PATH * 3, L"\\??\\%ls", path);
    ustr(&u, nt); oattr(&o, NULL, &u);
    s = pNtCreateFile(&f, FILE_READ_DATA | FILE_WRITE_DATA | SYNCHRONIZE, &o, &io, NULL, 0, what == 1 ? 0 : what == 3 ? 1 : 7, FILE_OPEN_, FILE_SYNC, NULL, 0);
    if (s) return 0x7201;
    if (what == 0) s = lk_lock(f, LK_AT, 1, 0, TRUE);
    if (what == 2) {
        s = make_section(&sec, SECTION_MAP_READ | SECTION_MAP_WRITE, 0, PAGE_READWRITE, SEC_COMMIT, f);
        if (!s) s = pNtMapViewOfSection(sec, CUR, &at, 0, 0, NULL, &n, 1, 0, PAGE_READWRITE);
    }
    if (s) return 0x7202;
    swprintf(mark, MAX_PATH * 3, L"%ls.ready", path);
    done = CreateFileW(mark, GENERIC_WRITE, 0, NULL, CREATE_NEW, FILE_ATTRIBUTE_NORMAL, NULL);
    if (done == INVALID_HANDLE_VALUE) return 0x7203;
    CloseHandle(done);
    Sleep(XP_WAIT * 2); /* 父进程会在这之前结束它；万一没有，到时候自己走 */
    return 0x7204;
}

/* 打开文件（共享读写删），再照几号做那件事：0 号独占锁、2 号截成 4 个字节；1 号只看打不打得开。答第一个不是 0 的状态 */
static NTS xproc_try(const WCHAR *leaf, int what)
{
    struct fi_name nn; IOSB io; HANDLE g = NULL; LONGLONG e = 4;
    NTS s = pNtCreateFile(&g, FILE_READ_DATA | FILE_WRITE_DATA | SYNCHRONIZE, fi_path(&nn, leaf), &io, NULL, 0, 7, FILE_OPEN_, FILE_SYNC, NULL, 0);
    if (!s && what == 0 && !(s = lk_lock(g, LK_AT, 1, 0, TRUE))) lk_unlock(g, LK_AT, 1, 0);
    if (!s && what == 2) s = pNtSetInformationFile(g, &io, &e, 8, 20);
    if (g) pNtClose(g);
    return s;
}

/* 一道题：建文件、起子进程、等它亮事件，活着时试一次、结束它以后再试一次 */
static void xproc_one(const char *id, int what)
{
    WCHAR leaf[32], mark[40], path[MAX_PATH * 3], exe[MAX_PATH * 2], line[MAX_PATH * 6], ready[MAX_PATH * 3];
    STARTUPINFOW si; PROCESS_INFORMATION pi;
    int seen = 0, gone, i; NTS alive = 0, after = 0; DWORD n;
    swprintf(leaf, 32, L"\\xproc%d.dat", what);
    swprintf(mark, 40, L"%ls.ready", leaf);
    swprintf(path, MAX_PATH * 3, L"%ls%ls", dir, leaf);
    swprintf(ready, MAX_PATH * 3, L"%ls%ls", dir, mark);
    fi_write(leaf, "0123456789abcdef");
    n = GetModuleFileNameW(NULL, exe, MAX_PATH * 2);
    if (!n || n >= MAX_PATH * 2) { SAY(id, "setup=exe"); fi_remove(leaf); return; }
    swprintf(line, MAX_PATH * 6, L"\"%ls\" killchild %d \"%ls\"", exe, what, path);
    memset(&si, 0, sizeof(si)); si.cb = sizeof(si);
    if (!CreateProcessW(exe, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) {
        SAY(id, "setup=child"); fi_remove(leaf); return;
    }
    CloseHandle(pi.hThread);
    /* 等报到的文件出来，最多 XP_WAIT 毫秒；子进程先退出了就不等 */
    for (i = 0; i < XP_WAIT / 5 && !seen; i++) {
        if (WaitForSingleObject(pi.hProcess, 5) == WAIT_OBJECT_0) break;
        seen = GetFileAttributesW(ready) != INVALID_FILE_ATTRIBUTES;
    }
    if (seen) alive = xproc_try(leaf, what);
    TerminateProcess(pi.hProcess, 0x7300);
    gone = WaitForSingleObject(pi.hProcess, XP_WAIT) == WAIT_OBJECT_0;
    if (seen && gone) after = xproc_try(leaf, what);
    if (!seen) { DWORD code = 0; GetExitCodeProcess(pi.hProcess, &code); SAY(id, "ready=0 child=%08lX", (unsigned long)code); }
    else SAY(id, "ready=1 alive=%08lX gone=%d after=%08lX", CODE(alive), gone, CODE(after));
    CloseHandle(pi.hProcess);
    DeleteFileW(ready);
    fi_remove(leaf);
}

static void q_xproc(void)
{
    if (!lk_load()) return;
    xproc_one("NtLockFile/killed_child_lock", 0);
    xproc_one("NtCreateFile/killed_child_share_none", 1);
    xproc_one("NtSetInformationFile/killed_child_section", 2);
}
