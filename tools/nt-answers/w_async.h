/* SPDX-License-Identifier: MIT
 * 给线程排队的调用、监看登记项（里程碑 M9：VLC 停线程靠 QueueUserAPC，没有它关不掉；Qt 靠 RegNotifyChangeKeyValue 盯主题）。
 * 文档「QueueUserAPC」「Asynchronous Procedure Calls」「SleepEx」「WaitForSingleObjectEx」「WaitForMultipleObjectsEx」
 * 「SignalObjectAndWait」「MsgWaitForMultipleObjectsEx」「RegNotifyChangeKeyValue」「RegRenameKey」。
 * window.c 在 probe_sysmenu() 以后调 probe_async()。 */
static volatile LONG as_ran;
static char as_order[64];
static HANDLE as_go, as_ready, as_never;

static void as_note(char c)
{
    size_t n = strlen(as_order);
    if (n + 1 < sizeof as_order) { as_order[n] = c; as_order[n + 1] = 0; }
}

static VOID CALLBACK as_call(ULONG_PTR p)
{
    InterlockedIncrement(&as_ran);
    as_note((char)p);
}

/* 在排队的调用里再排一个、在里头等 */
static VOID CALLBACK as_again(ULONG_PTR p)
{
    InterlockedIncrement(&as_ran);
    as_note((char)p);
    if (p == 'a') QueueUserAPC(as_again, GetCurrentThread(), 'b');
    if (p == 'n') { as_note((char)('0' + (SleepEx(0, TRUE) == WAIT_IO_COMPLETION))); as_note('N'); }
}

static DWORD CALLBACK as_thread(void *how)
{
    DWORD r = 99;
    SetEvent(as_ready);
    switch ((int)(LONG_PTR)how) {
    case 0: r = SleepEx(5000, TRUE); break;
    case 1: r = WaitForSingleObjectEx(as_never, 5000, TRUE); break;
    case 2: { HANDLE two[2]; two[0] = as_never; two[1] = as_go; r = WaitForMultipleObjectsEx(2, two, TRUE, 5000, TRUE); break; }
    case 3: r = MsgWaitForMultipleObjectsEx(1, &as_never, 5000, QS_ALLINPUT, MWMO_ALERTABLE); break;
    case 4: r = WaitForSingleObject(as_go, 5000); break; /* 叫不醒的 */
    case 5: r = SignalObjectAndWait(as_ready, as_never, 5000, TRUE); break;
    }
    return r;
}

static void as_other(const char *name, int how)
{
    DWORD id, code = 0, queued;
    HANDLE t;
    ResetEvent(as_ready);
    ResetEvent(as_go);
    as_ran = 0;
    as_order[0] = 0;
    t = CreateThread(NULL, 0, as_thread, (void *)(LONG_PTR)how, 0, &id);
    WaitForSingleObject(as_ready, 5000);
    Sleep(50);
    queued = QueueUserAPC(as_call, t, 'x');
    Sleep(50);
    if (how == 4) { printf("Window/apc_%s\tqueued=%d before=%ld", name, queued != 0, as_ran); SetEvent(as_go); }
    else printf("Window/apc_%s\tqueued=%d", name, queued != 0);
    WaitForSingleObject(t, 6000);
    GetExitCodeThread(t, &code);
    printf(" code=%lx ran=%ld", code, as_ran);
    SetLastError(0xdead);
    queued = QueueUserAPC(as_call, t, 'y');
    printf(" after_exit=%d,e%lx\n", queued != 0, GetLastError());
    CloseHandle(t);
}

static void as_reset(void) { as_ran = 0; as_order[0] = 0; }

static void probe_async(void)
{
    HANDLE me = GetCurrentThread(), t;
    DWORD r, id;
    as_go = CreateEventW(NULL, TRUE, FALSE, NULL);
    as_ready = CreateEventW(NULL, TRUE, FALSE, NULL);
    as_never = CreateEventW(NULL, TRUE, FALSE, NULL);

    /* 排给自己：按先后，能叫醒的那一回一口气全跑完；叫不醒的等不跑 */
    as_reset();
    QueueUserAPC(as_call, me, '1');
    QueueUserAPC(as_call, me, '2');
    QueueUserAPC(as_call, me, '3');
    Sleep(1);
    printf("Window/apc_self\tsleep=%ld", as_ran);
    r = SleepEx(1000, TRUE);
    printf(" ex=%lx order=%s", r, as_order);
    printf(" then=%lx\n", SleepEx(1, TRUE));
    as_reset();
    QueueUserAPC(as_call, me, '1');
    printf("Window/apc_zero\tsleep=%lx", SleepEx(0, TRUE));
    QueueUserAPC(as_call, me, '2');
    printf(" wait=%lx order=%s\n", WaitForSingleObjectEx(as_never, 0, TRUE), as_order);
    /* 等的东西已经好了：先跑排着的还是先答好了 */
    as_reset();
    SetEvent(as_go);
    QueueUserAPC(as_call, me, '1');
    r = WaitForSingleObjectEx(as_go, 1000, TRUE);
    printf("Window/apc_ready\twait=%lx ran=%ld", r, as_ran);
    r = WaitForSingleObjectEx(as_go, 1000, TRUE);
    printf(" again=%lx ran=%ld\n", r, as_ran);
    SleepEx(0, TRUE);
    /* 自动复位的事件：跑排着的那一回不吃掉它 */
    {
        HANDLE one = CreateEventW(NULL, FALSE, TRUE, NULL);
        as_reset();
        QueueUserAPC(as_call, me, '1');
        r = WaitForSingleObjectEx(one, 1000, TRUE);
        printf("Window/apc_auto\twait=%lx ran=%ld left=%lx", r, as_ran, WaitForSingleObject(one, 0));
        SleepEx(0, TRUE);
        printf(" after=%ld\n", as_ran);
        CloseHandle(one);
    }
    ResetEvent(as_go);
    /* 在排队的调用里再排一个、在里头再等 */
    as_reset();
    QueueUserAPC(as_again, me, 'a');
    r = SleepEx(100, TRUE);
    printf("Window/apc_in_apc\tex=%lx order=%s", r, as_order);
    r = SleepEx(0, TRUE);
    printf(" then=%lx order=%s\n", r, as_order);
    as_reset();
    QueueUserAPC(as_again, me, 'n');
    QueueUserAPC(as_call, me, 'm');
    r = SleepEx(100, TRUE);
    printf("Window/apc_nested\tex=%lx order=%s\n", r, as_order);

    as_other("sleep", 0);
    as_other("wait_one", 1);
    as_other("wait_all", 2);
    as_other("msg_wait", 3);
    as_other("deaf", 4);
    as_other("signal_and_wait", 5);

    /* 挂着的线程先排，跑起来以前先跑排着的 */
    as_reset();
    SetEvent(as_go);
    t = CreateThread(NULL, 0, as_thread, (void *)4, CREATE_SUSPENDED, &id);
    r = QueueUserAPC(as_call, t, 's');
    Sleep(20);
    printf("Window/apc_before_start\tqueued=%d ran=%ld", r != 0, as_ran);
    ResumeThread(t);
    WaitForSingleObject(t, 5000);
    printf(" after=%ld\n", as_ran);
    CloseHandle(t);
    SetLastError(0xdead);
    r = QueueUserAPC(as_call, (HANDLE)(ULONG_PTR)0x12344, 'x');
    printf("Window/apc_bad\tqueued=%d e%lx", r != 0, GetLastError());
    SetLastError(0xdead);
    r = QueueUserAPC(as_call, as_go, 'x');
    printf(" event=%d e%lx\n", r != 0, GetLastError());

    /* 监看登记项 */
    {
        HKEY top, sub, other;
        HANDLE e = CreateEventW(NULL, FALSE, FALSE, NULL);
        DWORD v = 1;
        LONG a;
#define AS_KEY L"Software\\KeainieNotify"
#define AS_LOOK() (WaitForSingleObject(e, 200) == WAIT_OBJECT_0)
        RegDeleteTreeW(HKEY_CURRENT_USER, AS_KEY);
        RegCreateKeyExW(HKEY_CURRENT_USER, AS_KEY, 0, NULL, 0, KEY_ALL_ACCESS, NULL, &top, NULL);
        a = RegNotifyChangeKeyValue(top, FALSE, REG_NOTIFY_CHANGE_NAME, e, TRUE);
        printf("Window/notify_name\tarm=%ld quiet=%d", a, AS_LOOK());
        RegSetValueExW(top, L"v", 0, REG_DWORD, (BYTE *)&v, 4);
        printf(" value=%d", AS_LOOK());
        RegCreateKeyExW(top, L"sub", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &sub, NULL);
        printf(" subkey=%d", AS_LOOK());
        RegCreateKeyExW(top, L"sub2", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &other, NULL);
        printf(" once=%d", AS_LOOK());
        RegCloseKey(other);
        RegNotifyChangeKeyValue(top, FALSE, REG_NOTIFY_CHANGE_NAME, e, TRUE);
        (void)AS_LOOK();
        RegDeleteKeyW(top, L"sub2");
        printf(" delete=%d\n", AS_LOOK());
        a = RegNotifyChangeKeyValue(top, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
        (void)AS_LOOK();
        RegSetValueExW(sub, L"v", 0, REG_DWORD, (BYTE *)&v, 4);
        printf("Window/notify_value\tarm=%ld in_subkey=%d", a, AS_LOOK());
        RegSetValueExW(top, L"v", 0, REG_DWORD, (BYTE *)&v, 4);
        printf(" same_value=%d", AS_LOOK());
        RegNotifyChangeKeyValue(top, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
        (void)AS_LOOK();
        RegDeleteValueW(top, L"v");
        printf(" delete=%d\n", AS_LOOK());
        a = RegNotifyChangeKeyValue(top, TRUE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
        (void)AS_LOOK();
        v = 2;
        RegSetValueExW(sub, L"v", 0, REG_DWORD, (BYTE *)&v, 4);
        printf("Window/notify_tree\tarm=%ld in_subkey=%d\n", a, AS_LOOK());
        /* 关掉句柄也算响 */
        RegNotifyChangeKeyValue(top, FALSE, REG_NOTIFY_CHANGE_LAST_SET, e, TRUE);
        (void)AS_LOOK();
        RegCloseKey(top);
        printf("Window/notify_close\tclosed=%d\n", AS_LOOK());
        RegOpenKeyExW(HKEY_CURRENT_USER, AS_KEY, 0, KEY_ALL_ACCESS, &top);
        a = RegNotifyChangeKeyValue(top, FALSE, 0, e, TRUE);
        printf("Window/notify_bad\tnothing=%ld", a);
        a = RegNotifyChangeKeyValue(top, FALSE, 0x100, e, TRUE);
        printf(" unknown=%ld", a);
        a = RegNotifyChangeKeyValue(top, FALSE, REG_NOTIFY_CHANGE_NAME, NULL, TRUE);
        printf(" no_event=%ld", a);
        RegOpenKeyExW(HKEY_CURRENT_USER, AS_KEY, 0, KEY_QUERY_VALUE, &other);
        a = RegNotifyChangeKeyValue(other, FALSE, REG_NOTIFY_CHANGE_NAME, e, TRUE);
        printf(" no_access=%ld\n", a);
        RegCloseKey(other);
        /* 改名 */
        a = RegRenameKey(top, L"sub", L"new");
        printf("Window/rename_key\trename=%ld", a);
        v = 0;
        id = 4;
        a = RegGetValueW(top, L"new", L"v", RRF_RT_REG_DWORD, NULL, &v, &id);
        printf(" read=%ld,%lu old=%ld", a, v, RegOpenKeyExW(top, L"sub", 0, KEY_READ, &other));
        RegCreateKeyExW(top, L"taken", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &other, NULL);
        RegCloseKey(other);
        printf(" taken=%ld", RegRenameKey(top, L"new", L"taken"));
        printf(" missing=%ld", RegRenameKey(top, L"nosuch", L"z"));
        v = 7;
        a = RegSetValueExW(sub, L"w", 0, REG_DWORD, (BYTE *)&v, 4);
        printf(" old_handle=%ld,%ld\n", a, RegGetValueW(top, L"new", L"w", RRF_RT_REG_DWORD, NULL, &v, &id));
        RegCloseKey(sub);
        RegCloseKey(top);
        RegDeleteTreeW(HKEY_CURRENT_USER, AS_KEY);
        CloseHandle(e);
    }
    CloseHandle(as_go);
    CloseHandle(as_ready);
    CloseHandle(as_never);
}
