/* SPDX-License-Identifier: MIT
 * 有名字的管道等人来连（ConnectNamedPipe，也就是 NtFsControlFile 的 FSCTL_PIPE_LISTEN；v5-23 出题，里程碑 M6：
 * osu! 的单实例通信在底座上等连接时答 Request not supported，一直重试、把通知堆满）。只在整卷问，前缀 PipeListen/。
 * 文档：「ConnectNamedPipe」「DisconnectNamedPipe」「CreateNamedPipeW」「GetOverlappedResult」「GetQueuedCompletionStatus」。
 * 每个等都有时限，底座、Wine 没做好时答 timeout，不会卡住整卷。 */

static const WCHAR *lis_name(int n)
{
    static WCHAR name[64];
    swprintf(name, 64, L"\\\\.\\pipe\\keainie-listen-%lu-%d", (unsigned long)GetCurrentProcessId(), n);
    return name;
}

static HANDLE lis_server(int n, DWORD extra)
{
    return CreateNamedPipeW(lis_name(n), PIPE_ACCESS_DUPLEX | extra, PIPE_TYPE_BYTE | PIPE_WAIT, 1, 512, 512, 0, NULL);
}

static HANDLE lis_client(int n)
{
    return CreateFileW(lis_name(n), GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
}

/* 隔一会儿去连的那一边 */
struct lis_late { int n; HANDLE client; };
static DWORD WINAPI lis_connect_later(void *arg)
{
    struct lis_late *late = arg;
    Sleep(100);
    late->client = lis_client(late->n);
    return 0;
}

/* 在另一条线程里等连接（同步的会一直等，放到线程里才好设时限） */
struct lis_wait { HANDLE server; BOOL ok; DWORD error; };
static DWORD WINAPI lis_connect_blocking(void *arg)
{
    struct lis_wait *w = arg;
    SetLastError(0);
    w->ok = ConnectNamedPipe(w->server, NULL);
    w->error = GetLastError();
    return 0;
}

static void q_listen(void)
{
    HANDLE server, client, thread, waiter, event, port; struct lis_late late; struct lis_wait w;
    OVERLAPPED ov, *got_ov; DWORD n, got, wait, error; ULONG_PTR key; BOOL ok; char buf[8];

    /* 同步的管道，对面已经连上了再等：马上答 535（ERROR_PIPE_CONNECTED） */
    server = lis_server(1, 0);
    client = lis_client(1);
    SetLastError(0);
    ok = ConnectNamedPipe(server, NULL);
    SAY("PipeListen/sync_already", "ok=%d error=%lu", ok ? 1 : 0, (unsigned long)GetLastError());
    CloseHandle(client);
    /* 对面连上又关了再等：232（ERROR_NO_DATA） */
    SetLastError(0);
    ok = ConnectNamedPipe(server, NULL);
    SAY("PipeListen/sync_closed_before", "ok=%d error=%lu", ok ? 1 : 0, (unsigned long)GetLastError());
    /* 断开以后再等：没人来连，一直等；隔 100 毫秒有人来连 */
    SAY("PipeListen/disconnect", "%d", DisconnectNamedPipe(server) ? 1 : 0);
    late.n = 1; late.client = INVALID_HANDLE_VALUE;
    thread = CreateThread(NULL, 0, lis_connect_later, &late, 0, NULL);
    w.server = server; w.ok = FALSE; w.error = 0;
    waiter = CreateThread(NULL, 0, lis_connect_blocking, &w, 0, NULL);
    wait = WaitForSingleObject(waiter, 3000);
    SAY("PipeListen/sync_wait", "wait=%lu ok=%d client=%d", (unsigned long)wait, w.ok ? 1 : 0,
        late.client != INVALID_HANDLE_VALUE ? 1 : 0);
    WaitForSingleObject(thread, 3000);
    /* 连上以后数据照常走 */
    n = 0; memset(buf, 0, sizeof(buf));
    WriteFile(late.client, "hi", 2, &n, NULL);
    ok = ReadFile(server, buf, sizeof(buf), &got, NULL);
    SAY("PipeListen/sync_data", "ok=%d got=%lu text=%.2s", ok ? 1 : 0, (unsigned long)got, buf);
    /* 服务这一边断开以后，客户那一边写：答什么错 */
    DisconnectNamedPipe(server);
    SetLastError(0);
    ok = WriteFile(late.client, "x", 1, &n, NULL);
    SAY("PipeListen/client_after_disconnect", "ok=%d error=%lu", ok ? 1 : 0, (unsigned long)GetLastError());
    if (wait == WAIT_TIMEOUT) TerminateThread(waiter, 0);
    CloseHandle(late.client); CloseHandle(thread); CloseHandle(waiter); CloseHandle(server);

    /* 异步的管道：没人连时答 997，OVERLAPPED 里是 PENDING，事件不亮；有人连上事件亮、结果 0 字节 */
    server = lis_server(2, FILE_FLAG_OVERLAPPED);
    event = CreateEventW(NULL, TRUE, TRUE, NULL);
    memset(&ov, 0, sizeof(ov)); ov.hEvent = event;
    SetLastError(0);
    ok = ConnectNamedPipe(server, &ov);
    error = GetLastError();
    SAY("PipeListen/async_pending", "ok=%d error=%lu internal=%lx event=%lu", ok ? 1 : 0, (unsigned long)error,
        (unsigned long)ov.Internal, (unsigned long)WaitForSingleObject(event, 0));
    /* 已经在等了再等一次 */
    {
        OVERLAPPED again; memset(&again, 0, sizeof(again));
        again.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
        SetLastError(0);
        ok = ConnectNamedPipe(server, &again);
        SAY("PipeListen/async_twice", "ok=%d error=%lu", ok ? 1 : 0, (unsigned long)GetLastError());
        CloseHandle(again.hEvent);
    }
    client = lis_client(2);
    wait = WaitForSingleObject(event, 2000);
    got = 77;
    ok = GetOverlappedResult(server, &ov, &got, FALSE);
    SAY("PipeListen/async_connected", "wait=%lu ok=%d got=%lu internal=%lx", (unsigned long)wait, ok ? 1 : 0,
        (unsigned long)got, (unsigned long)ov.Internal);
    CloseHandle(client);
    /* 对面已经连上了再等（异步）：535，事件怎样 */
    DisconnectNamedPipe(server);
    client = lis_client(2);
    ResetEvent(event);
    memset(&ov, 0, sizeof(ov)); ov.hEvent = event;
    SetLastError(0);
    ok = ConnectNamedPipe(server, &ov);
    error = GetLastError();
    SAY("PipeListen/async_already", "client=%d ok=%d error=%lu event=%lu", client != INVALID_HANDLE_VALUE,
        ok ? 1 : 0, (unsigned long)error, (unsigned long)WaitForSingleObject(event, 0));
    CloseHandle(client);
    /* 等着的时候服务这一边断开：等的那次怎么收场 */
    DisconnectNamedPipe(server);
    ResetEvent(event);
    memset(&ov, 0, sizeof(ov)); ov.hEvent = event;
    ConnectNamedPipe(server, &ov);
    SetLastError(0);
    ok = DisconnectNamedPipe(server);
    error = GetLastError();
    wait = WaitForSingleObject(event, 2000);
    {
        BOOL result; DWORD result_error;
        SetLastError(0);
        got = 77;
        result = GetOverlappedResult(server, &ov, &got, FALSE);
        result_error = GetLastError();
        SAY("PipeListen/disconnect_while_waiting", "ok=%d error=%lu wait=%lu result=%d result_error=%lu", ok ? 1 : 0,
            (unsigned long)error, (unsigned long)wait, result ? 1 : 0, (unsigned long)result_error);
    }
    CloseHandle(server);

    /* 关联了 IO 完成端口：连上来一个包，0 字节、键和 OVERLAPPED 对得上 */
    server = lis_server(3, FILE_FLAG_OVERLAPPED);
    port = CreateIoCompletionPort(server, NULL, 0x55, 0);
    memset(&ov, 0, sizeof(ov));
    SetLastError(0);
    ok = ConnectNamedPipe(server, &ov);
    SAY("PipeListen/port_pending", "ok=%d error=%lu", ok ? 1 : 0, (unsigned long)GetLastError());
    client = lis_client(3);
    got = 77; key = 0; got_ov = NULL;
    ok = GetQueuedCompletionStatus(port, &got, &key, &got_ov, 2000);
    SAY("PipeListen/port_packet", "ok=%d got=%lu key=%lx same_ov=%d", ok ? 1 : 0, (unsigned long)got,
        (unsigned long)key, got_ov == &ov);
    CloseHandle(client); CloseHandle(server); CloseHandle(port); CloseHandle(event);
}
