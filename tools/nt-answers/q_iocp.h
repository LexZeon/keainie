/* SPDX-License-Identifier: MIT
 * IO 完成端口（v5-21 出题，里程碑 M6：.NET 8 的线程池开头就建一个，建不了整个程序退出「Failed to create an IO completion port」）。
 * 只在整卷问，用 kernel32 的公开函数。前缀 IoCompletion/。
 * 文档：「I/O Completion Ports」「CreateIoCompletionPort」「PostQueuedCompletionStatus」「GetQueuedCompletionStatus」
 * 「GetQueuedCompletionStatusEx」「OVERLAPPED_ENTRY」「SetFileCompletionNotificationModes」「Synchronous and Asynchronous I/O」。
 * Nt 那一层（NtCreateIoCompletion、NtSetIoCompletion、NtRemoveIoCompletion、NtRemoveIoCompletionEx、FileCompletionInformation）
 * 没有公开文档，参数照 Wine 的 winternl.h 当线索，答什么照这里真 Windows 的答案。
 * 不打句柄、指针的值，只打是谁（第几个 OVERLAPPED、哪个键）。 */

#ifndef FILE_SKIP_COMPLETION_PORT_ON_SUCCESS
#define FILE_SKIP_COMPLETION_PORT_ON_SUCCESS 0x1
#endif

typedef BOOL (WINAPI *io_get_ex_t)(HANDLE, OVERLAPPED_ENTRY *, ULONG, ULONG *, DWORD, BOOL);
typedef BOOL (WINAPI *io_skip_t)(HANDLE, UCHAR);

static OVERLAPPED io_ov[4];

/* 是哪个 OVERLAPPED：0..3，NULL 是 n，别的是 ? */
static char io_which(const OVERLAPPED *ov)
{
    int i;
    if (!ov) return 'n';
    for (i = 0; i < 4; i++) if (ov == &io_ov[i]) return (char)('0' + i);
    return '?';
}

/* 取一个包，打出成功没有、错误码、字节数、键、哪个 OVERLAPPED */
static void io_take(const char *id, HANDLE port, DWORD ms)
{
    DWORD bytes = 0xdead; ULONG_PTR key = 0xbeef; OVERLAPPED *ov = (OVERLAPPED *)(ULONG_PTR)1; BOOL ok;
    SetLastError(0);
    ok = GetQueuedCompletionStatus(port, &bytes, &key, &ov, ms);
    SAY(id, "ok=%d error=%lu bytes=%lx key=%lx ov=%c", ok ? 1 : 0, ok ? 0ul : (unsigned long)GetLastError(), (unsigned long)bytes,
        (unsigned long)key, ov == (OVERLAPPED *)(ULONG_PTR)1 ? 'u' : io_which(ov));
}

static void q_iocp(void)
{
    HMODULE k32 = GetModuleHandleW(L"kernel32.dll");
    io_get_ex_t get_ex = (io_get_ex_t)(void *)GetProcAddress(k32, "GetQueuedCompletionStatusEx");
    io_skip_t skip = (io_skip_t)(void *)GetProcAddress(k32, "SetFileCompletionNotificationModes");
    HANDLE port, port2, file, pipe, client; OVERLAPPED_ENTRY entries[4]; ULONG removed; BOOL ok; DWORD done, wait; char buf[16];
    WCHAR name[64];

    /* 建：只建端口；给已有的端口再关联一个不是文件的 */
    port = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 0);
    SAY("IoCompletion/create", "made=%d error=%lu", port != NULL, port ? 0ul : (unsigned long)GetLastError());
    if (!port) return;
    SetLastError(0);
    port2 = CreateIoCompletionPort(INVALID_HANDLE_VALUE, port, 5, 0);
    SAY("IoCompletion/create_with_existing", "made=%d error=%lu", port2 != NULL, port2 ? 0ul : (unsigned long)GetLastError());
    if (port2 && port2 != port) CloseHandle(port2);
    /* 空的时候：等 0 毫秒、等 30 毫秒；端口本身能不能等 */
    io_take("IoCompletion/empty_now", port, 0);
    io_take("IoCompletion/empty_wait", port, 30);
    SAY("IoCompletion/wait_on_port_empty", "%lx", (unsigned long)WaitForSingleObject(port, 0));
    /* 自己放三个包，先进先出；放进去以后端口算不算有信号 */
    PostQueuedCompletionStatus(port, 10, 1, &io_ov[0]);
    PostQueuedCompletionStatus(port, 20, 2, &io_ov[1]);
    ok = PostQueuedCompletionStatus(port, 0, 3, NULL);
    SAY("IoCompletion/post", "ok=%d", ok ? 1 : 0);
    SAY("IoCompletion/wait_on_port_full", "%lx", (unsigned long)WaitForSingleObject(port, 0));
    io_take("IoCompletion/take_first", port, 0);
    io_take("IoCompletion/take_second", port, 0);
    io_take("IoCompletion/take_null_ov", port, 0);
    io_take("IoCompletion/take_after_all", port, 0);
    /* 一次取几个 */
    if (get_ex) {
        PostQueuedCompletionStatus(port, 7, 8, &io_ov[2]);
        PostQueuedCompletionStatus(port, 9, 10, &io_ov[3]);
        memset(entries, 0xa5, sizeof(entries)); removed = 99;
        ok = get_ex(port, entries, 4, &removed, 0, FALSE);
        SAY("IoCompletion/ex_two", "ok=%d removed=%lu first=%lx,%lx,%c second=%lx,%lx,%c", ok ? 1 : 0, (unsigned long)removed,
            (unsigned long)entries[0].lpCompletionKey, (unsigned long)entries[0].dwNumberOfBytesTransferred, io_which(entries[0].lpOverlapped),
            (unsigned long)entries[1].lpCompletionKey, (unsigned long)entries[1].dwNumberOfBytesTransferred, io_which(entries[1].lpOverlapped));
        removed = 99; SetLastError(0);
        ok = get_ex(port, entries, 4, &removed, 0, FALSE);
        SAY("IoCompletion/ex_empty", "ok=%d error=%lu removed=%lu", ok ? 1 : 0, ok ? 0ul : (unsigned long)GetLastError(), (unsigned long)removed);
        PostQueuedCompletionStatus(port, 1, 1, NULL); PostQueuedCompletionStatus(port, 2, 2, NULL);
        removed = 99;
        ok = get_ex(port, entries, 1, &removed, 0, FALSE);
        SAY("IoCompletion/ex_one_of_two", "ok=%d removed=%lu key=%lx", ok ? 1 : 0, (unsigned long)removed, (unsigned long)entries[0].lpCompletionKey);
        io_take("IoCompletion/ex_left_one", port, 0);
    }
    /* 文件关联到端口：异步写完了来一个包 */
    file = CreateFileW(test_file(), GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_OVERLAPPED, NULL);
    SetLastError(0);
    port2 = CreateIoCompletionPort(file, port, 0x77, 0);
    SAY("IoCompletion/associate_file", "same_port=%d error=%lu", port2 == port, port2 ? 0ul : (unsigned long)GetLastError());
    SetLastError(0);
    port2 = CreateIoCompletionPort(file, port, 0x78, 0);
    SAY("IoCompletion/associate_twice", "made=%d error=%lu", port2 != NULL, port2 ? 0ul : (unsigned long)GetLastError());
    memset(&io_ov[0], 0, sizeof(OVERLAPPED));
    SetLastError(0);
    ok = WriteFile(file, "keainie", 7, NULL, &io_ov[0]);
    SAY("IoCompletion/file_write", "ok=%d error=%lu", ok ? 1 : 0, ok ? 0ul : (unsigned long)GetLastError());
    io_take("IoCompletion/file_write_packet", port, 2000);
    /* 读到文件尾以后：失败的读有没有包 */
    memset(&io_ov[1], 0, sizeof(OVERLAPPED)); io_ov[1].Offset = 100;
    SetLastError(0);
    ok = ReadFile(file, buf, sizeof(buf), NULL, &io_ov[1]);
    SAY("IoCompletion/file_read_eof", "ok=%d error=%lu", ok ? 1 : 0, ok ? 0ul : (unsigned long)GetLastError());
    io_take("IoCompletion/file_read_eof_packet", port, 200);
    /* 成功了不要包（SetFileCompletionNotificationModes） */
    if (skip) {
        ok = skip(file, FILE_SKIP_COMPLETION_PORT_ON_SUCCESS);
        memset(&io_ov[2], 0, sizeof(OVERLAPPED));
        SetLastError(0);
        done = 0;
        ok = WriteFile(file, "x", 1, &done, &io_ov[2]);
        SAY("IoCompletion/skip_write", "ok=%d error=%lu", ok ? 1 : 0, ok ? 0ul : (unsigned long)GetLastError());
        io_take("IoCompletion/skip_write_packet", port, 200);
    }
    CloseHandle(file);
    DeleteFileW(test_file());
    /* 管道：先挂一个读（还没东西），另一头写了才完成 */
    swprintf(name, 64, L"\\\\.\\pipe\\keainie-iocp-%lu", GetCurrentProcessId());
    pipe = CreateNamedPipeW(name, PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, 0, 1, 64, 64, 0, NULL);
    client = CreateFileW(name, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    CreateIoCompletionPort(pipe, port, 0x99, 0);
    memset(&io_ov[3], 0, sizeof(OVERLAPPED));
    SetLastError(0);
    ok = ReadFile(pipe, buf, sizeof(buf), NULL, &io_ov[3]);
    SAY("IoCompletion/pipe_read", "ok=%d error=%lu", ok ? 1 : 0, ok ? 0ul : (unsigned long)GetLastError());
    io_take("IoCompletion/pipe_read_nothing_yet", port, 0);
    WriteFile(client, "abc", 3, &done, NULL);
    io_take("IoCompletion/pipe_read_packet", port, 2000);
    wait = GetOverlappedResult(pipe, &io_ov[3], &done, FALSE);
    SAY("IoCompletion/pipe_read_result", "ok=%d done=%lu text=%.3s", wait ? 1 : 0, (unsigned long)done, buf);
    CloseHandle(client);
    CloseHandle(pipe);
    CloseHandle(port);
}
