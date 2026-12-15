/* SPDX-License-Identifier: MIT
 * 有名字的对象（ADR 0288）：Win32 的 CreateEvent、OpenEvent、CreateMutex、OpenMutex、CreateSemaphore、OpenSemaphore、
 * CreateFileMapping、OpenFileMapping（kernelbase 照会话的 BaseNamedObjects 找，走 NtCreate/NtOpen 那几个），
 * 同一个进程里：两次建、打开、没有的、类型不对、权限不够、关完名字没了、Local\ 和 Global\、名字里有 \、空名字；
 * 跨进程：子进程（probe.exe namedchild <几号> <父进程号>）开父进程建的对象，做一件事，退出码就是答案。
 * 游戏常用的：有名字的互斥体防开两个（ERROR_ALREADY_EXISTS），启动器和游戏用有名字的事件、file mapping 握手。
 * 公开依据：文档「CreateEventW」「OpenEventW」「CreateMutexW」「OpenMutexW」「ReleaseMutex」「CreateSemaphoreW」「ReleaseSemaphore」
 * 「CreateFileMappingW」「OpenFileMappingW」「Kernel object namespaces」「Synchronization Object Security and Access Rights」「WaitForSingleObject」（WAIT_ABANDONED）。
 * 名字带父进程号，几次跑互不相干；不打句柄、时间。整卷 q_timer_resolution 后。子进程最多等 NM_WAIT 毫秒，父进程等子进程最多两倍。 */

#define NM_WAIT 5000

/* 名字：KeainieQ-<父进程号>-<后缀>，前面可以加 Local\、Global\ */
static void nm_name(WCHAR *out, const WCHAR *prefix, DWORD pid, const WCHAR *leaf)
{
    swprintf(out, 128, L"%lsKeainieQ-%lu-%ls", prefix, (unsigned long)pid, leaf);
}

/* 关掉不是 NULL 的几个句柄 */
static void nm_shut(HANDLE a, HANDLE b, HANDLE c, HANDLE d)
{
    HANDLE all[4] = { a, b, c, d }; int i;
    for (i = 0; i < 4; i++) if (all[i]) CloseHandle(all[i]);
}

/* 子进程：几号做什么见 q_named 里每道题；答案放在退出码里 */
static int named_child(int what, DWORD parent)
{
    WCHAR n[128], r[128]; HANDLE h, ready = NULL; DWORD w; LONG prev = -1;
    nm_name(r, L"", parent, L"ready");
    switch (what) {
    case 1: /* 开父进程的事件、触发它 */
        nm_name(n, L"", parent, L"ev");
        if (!(h = OpenEventW(EVENT_MODIFY_STATE, FALSE, n))) return 0x100 + (int)GetLastError();
        return SetEvent(h) ? 0 : 0x200 + (int)GetLastError();
    case 2: /* 开父进程的事件、等它 */
        nm_name(n, L"", parent, L"ev");
        if (!(h = OpenEventW(SYNCHRONIZE, FALSE, n))) return 0x100 + (int)GetLastError();
        return (int)WaitForSingleObject(h, NM_WAIT);
    case 3: /* 再建一次：答错误码，触发了的加 0x1000 */
        nm_name(n, L"", parent, L"ev");
        if (!(h = CreateEventW(NULL, FALSE, FALSE, n))) return 0x100 + (int)GetLastError();
        w = GetLastError();
        return (int)w + (WaitForSingleObject(h, 0) == WAIT_OBJECT_0 ? 0x1000 : 0);
    case 4: /* 防开两个的常见写法 */
        nm_name(n, L"", parent, L"single");
        if (!(h = CreateMutexW(NULL, FALSE, n))) return 0x100 + (int)GetLastError();
        return (int)GetLastError();
    case 5: case 6: /* 拿到父进程的互斥体，5 号不放就退出，6 号报到以后一直等着（父进程结束它） */
        nm_name(n, L"", parent, L"mx");
        if (!(h = OpenMutexW(SYNCHRONIZE | MUTEX_MODIFY_STATE, FALSE, n))) return 0x100 + (int)GetLastError();
        if ((w = WaitForSingleObject(h, NM_WAIT)) != WAIT_OBJECT_0) return 0x300 + (int)w;
        if (what == 5) return 0;
        if (!(ready = OpenEventW(EVENT_MODIFY_STATE, FALSE, r)) || !SetEvent(ready)) return 0x400 + (int)GetLastError();
        Sleep(NM_WAIT * 2);
        return 0x500;
    case 7: /* 开父进程的信号量，放两个，答原来的计数 */
        nm_name(n, L"", parent, L"sem");
        if (!(h = OpenSemaphoreW(SEMAPHORE_MODIFY_STATE, FALSE, n))) return 0x100 + (int)GetLastError();
        return ReleaseSemaphore(h, 2, &prev) ? (int)prev : 0x200 + (int)GetLastError();
    case 8: { /* 开父进程的 file mapping：开头是 hello 答 0，在 16 处写 world */
        char *p;
        nm_name(n, L"", parent, L"map");
        if (!(h = OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE, FALSE, n))) return 0x100 + (int)GetLastError();
        if (!(p = MapViewOfFile(h, FILE_MAP_READ | FILE_MAP_WRITE, 0, 0, 0))) return 0x200 + (int)GetLastError();
        memcpy(p + 16, "world", 6);
        return memcmp(p, "hello", 6) ? 1 : 0;
    }
    case 9: /* 自己建一个触发了的事件就退出：名字跟着没了吗 */
        nm_name(n, L"", parent, L"left");
        return CreateEventW(NULL, TRUE, TRUE, n) ? 0 : 0x100 + (int)GetLastError();
    case 10: /* 建一个触发了的事件，报到以后一直等着（父进程开了它再结束这个子进程） */
        nm_name(n, L"", parent, L"kept");
        if (!CreateEventW(NULL, TRUE, TRUE, n)) return 0x100 + (int)GetLastError();
        if (!(ready = OpenEventW(EVENT_MODIFY_STATE, FALSE, r)) || !SetEvent(ready)) return 0x400 + (int)GetLastError();
        Sleep(NM_WAIT * 2);
        return 0x500;
    case 11: /* 等父进程拿着的互斥体，等到了就放 */
        nm_name(n, L"", parent, L"mx2");
        if (!(h = OpenMutexW(SYNCHRONIZE | MUTEX_MODIFY_STATE, FALSE, n))) return 0x100 + (int)GetLastError();
        w = WaitForSingleObject(h, NM_WAIT);
        if (w == WAIT_OBJECT_0 && !ReleaseMutex(h)) return 0x200 + (int)GetLastError();
        return (int)w;
    case 12: /* 开 Global\ 和 Local\ 下父进程建的事件：会话里的从 Local\ 找得到，Global\ 的两种写法都看 */
        nm_name(n, L"Local\\", parent, L"loc");
        w = OpenEventW(SYNCHRONIZE, FALSE, n) ? 1 : 0;
        nm_name(n, L"Global\\", parent, L"glob");
        w |= OpenEventW(SYNCHRONIZE, FALSE, n) ? 2 : 0;
        nm_name(n, L"", parent, L"glob");
        w |= OpenEventW(SYNCHRONIZE, FALSE, n) ? 4 : 0;
        return (int)w;
    }
    return 0x7f;
}

/* 开子进程 probe.exe namedchild <what> <本进程号>，等它退出（最多 NM_WAIT 的两倍），答退出码；开不了、没退出答负数。
 * `keep` 不是 NULL 时不等，把进程句柄交出去 */
static long nm_spawn(int what, HANDLE *keep)
{
    WCHAR exe[MAX_PATH * 2], line[MAX_PATH * 3]; STARTUPINFOW si; PROCESS_INFORMATION pi; DWORD code = 0, n;
    n = GetModuleFileNameW(NULL, exe, MAX_PATH * 2);
    if (!n || n >= MAX_PATH * 2) return -1;
    swprintf(line, MAX_PATH * 3, L"\"%ls\" namedchild %d %lu", exe, what, (unsigned long)GetCurrentProcessId());
    memset(&si, 0, sizeof(si)); si.cb = sizeof(si);
    if (!CreateProcessW(exe, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi)) return -2;
    CloseHandle(pi.hThread);
    if (keep) { *keep = pi.hProcess; return 0; }
    if (WaitForSingleObject(pi.hProcess, NM_WAIT * 2) != WAIT_OBJECT_0) { TerminateProcess(pi.hProcess, 0x7300); CloseHandle(pi.hProcess); return -3; }
    GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    return (long)code;
}

/* 等子进程报到（父进程建的 ready 事件），再结束它、等它真的没了：答 报到了 + 2 × 没了 */
static int nm_kill_after_ready(HANDLE child, HANDLE ready)
{
    HANDLE both[2] = { ready, child };
    int seen = WaitForMultipleObjects(2, both, FALSE, NM_WAIT * 2) == WAIT_OBJECT_0;
    TerminateProcess(child, 0x7300);
    return seen + 2 * (WaitForSingleObject(child, NM_WAIT * 2) == WAIT_OBJECT_0);
}

static void q_named(void)
{
    DWORD me = GetCurrentProcessId(), e1, e2;
    WCHAR n[128], m[128]; HANDLE h1, h2, h3, h4; LONG prev = -1, prev2 = -1; long code;

    /* 同一个进程：事件两次建（第二次的参数不算），打开，没有的，大小写，类型不对，权限不够，关完名字没了 */
    nm_name(n, L"", me, L"same");
    h1 = CreateEventW(NULL, TRUE, FALSE, n); e1 = GetLastError();
    h2 = CreateEventW(NULL, FALSE, TRUE, n); e2 = GetLastError();
    { DWORD before = WaitForSingleObject(h1, 0), after, still;
      SetEvent(h2); after = WaitForSingleObject(h1, 0); still = WaitForSingleObject(h2, 0);
      SAY("Named/event_twice", "ok=%d first=%lu again=%lu before=%lX after=%lX still=%lX", h1 && h2, e1, e2, before, after, still); }
    h3 = OpenEventW(EVENT_MODIFY_STATE | SYNCHRONIZE, FALSE, n); e1 = GetLastError();
    SAY("Named/open_event", "ok=%d err=%lu reset=%d now=%lX", h3 != NULL, h3 ? 0 : e1, h3 ? ResetEvent(h3) : -1, WaitForSingleObject(h1, 0));
    nm_name(m, L"", me, L"none");
    SetLastError(0xa5a5);
    h4 = OpenEventW(SYNCHRONIZE, FALSE, m);
    SAY("Named/open_missing", "ok=%d err=%lu", h4 != NULL, GetLastError());
    if (h4) CloseHandle(h4);
    nm_name(m, L"", me, L"SAME");
    h4 = OpenEventW(SYNCHRONIZE, FALSE, m);
    SAY("Named/open_other_case", "ok=%d err=%lu", h4 != NULL, h4 ? 0 : GetLastError());
    if (h4) CloseHandle(h4);
    { HANDLE a, b, c, d; DWORD ea, eb, ec, ed;
      a = OpenMutexW(SYNCHRONIZE, FALSE, n); ea = GetLastError();
      b = CreateMutexW(NULL, FALSE, n); eb = GetLastError();
      c = CreateSemaphoreW(NULL, 0, 1, n); ec = GetLastError();
      d = OpenFileMappingW(FILE_MAP_READ, FALSE, n); ed = GetLastError();
      SAY("Named/wrong_type", "open_mutex=%d/%lu create_mutex=%d/%lu create_semaphore=%d/%lu open_mapping=%d/%lu",
          a != NULL, a ? 0 : ea, b != NULL, b ? 0 : eb, c != NULL, c ? 0 : ec, d != NULL, d ? 0 : ed);
      nm_shut(a, b, c, d); }
    h4 = OpenEventW(SYNCHRONIZE, FALSE, n);
    { BOOL set = h4 ? SetEvent(h4) : FALSE; DWORD e = GetLastError(), w = h4 ? WaitForSingleObject(h4, 0) : 0xffff;
      SAY("Named/open_sync_only", "ok=%d set=%d err=%lu wait=%lX", h4 != NULL, set, set ? 0 : e, w); }
    if (h4) CloseHandle(h4);
    h4 = OpenEventW(EVENT_MODIFY_STATE, FALSE, n);
    { DWORD w = h4 ? WaitForSingleObject(h4, 0) : 0xffff, e = GetLastError();
      SAY("Named/open_modify_only", "ok=%d wait=%lX err=%lu", h4 != NULL, w, w == WAIT_FAILED ? e : 0); }
    if (h4) CloseHandle(h4);
    if (h3) CloseHandle(h3);
    if (h2) CloseHandle(h2);
    if (h1) CloseHandle(h1);
    h4 = OpenEventW(SYNCHRONIZE, FALSE, n);
    SAY("Named/gone_after_close", "ok=%d err=%lu", h4 != NULL, h4 ? 0 : GetLastError());
    if (h4) CloseHandle(h4);

    /* Local\ 是会话里的那个目录，Global\ 是 \BaseNamedObjects；名字里别的 \ 是找不到路；空名字是没名字 */
    nm_name(n, L"Local\\", me, L"l1");
    h1 = CreateEventW(NULL, TRUE, FALSE, n); e1 = GetLastError();
    nm_name(m, L"", me, L"l1");
    h2 = OpenEventW(SYNCHRONIZE, FALSE, m); e2 = GetLastError();
    nm_name(m, L"Global\\", me, L"l1");
    h3 = OpenEventW(SYNCHRONIZE, FALSE, m);
    SAY("Named/local", "ok=%d err=%lu plain=%d/%lu global=%d/%lu", h1 != NULL, h1 ? e1 : e1, h2 != NULL, h2 ? 0 : e2, h3 != NULL, h3 ? 0 : GetLastError());
    nm_shut(h1, h2, h3, NULL);
    nm_name(n, L"Global\\", me, L"g1");
    h1 = CreateEventW(NULL, TRUE, FALSE, n); e1 = GetLastError();
    nm_name(m, L"", me, L"g1");
    h2 = OpenEventW(SYNCHRONIZE, FALSE, m); e2 = GetLastError();
    h3 = OpenEventW(SYNCHRONIZE, FALSE, n);
    SAY("Named/global", "ok=%d err=%lu plain=%d/%lu again=%d", h1 != NULL, e1, h2 != NULL, h2 ? 0 : e2, h3 != NULL);
    nm_shut(h1, h2, h3, NULL);
    swprintf(n, 128, L"KeainieQ-%lu\\sub", (unsigned long)me);
    h1 = CreateEventW(NULL, TRUE, FALSE, n);
    SAY("Named/backslash", "ok=%d err=%lu", h1 != NULL, h1 ? 0 : GetLastError());
    if (h1) CloseHandle(h1);
    SetLastError(0xa5a5);
    h1 = CreateEventW(NULL, TRUE, FALSE, L""); e1 = GetLastError();
    h2 = CreateEventW(NULL, TRUE, FALSE, L""); e2 = GetLastError();
    SAY("Named/empty", "ok=%d err=%lu again=%lu", h1 && h2, e1, e2);
    nm_shut(h1, h2, NULL, NULL);
    /* 系统调用这一层：名字是空的（长度 0），带 BaseNamedObjects 目录、不带目录，建出来的是不是没名字的新对象（两次建的不是同一个） */
    { USTR u; OATTR o; HANDLE dir = NULL, a = NULL, b = NULL; NTS sa, sb, sd;
      ustr(&u, L"\\BaseNamedObjects");
      memset(&o, 0, sizeof(o)); o.Length = sizeof(o); o.ObjectName = &u; o.Attributes = 0x40;
      sd = pNtOpenDirectoryObject(&dir, 0xf, &o);
      ustr(&u, L"");
      memset(&o, 0, sizeof(o)); o.Length = sizeof(o); o.RootDirectory = dir; o.ObjectName = &u; o.Attributes = 0x80;
      sa = pNtCreateEvent(&a, EVENT_ALL_ACCESS, &o, 0, FALSE);
      sb = pNtCreateEvent(&b, EVENT_ALL_ACCESS, &o, 0, FALSE);
      if (!sa && !sb) SetEvent(a);
      SAY("Named/nt_empty_name_with_root", "dir=%08lX first=%08lX again=%08lX same=%d", (unsigned long)sd, (unsigned long)sa, (unsigned long)sb,
          !sa && !sb ? WaitForSingleObject(b, 0) == WAIT_OBJECT_0 : -1);
      nm_shut(a, b, NULL, NULL); a = b = NULL;
      o.RootDirectory = NULL;
      sa = pNtCreateEvent(&a, EVENT_ALL_ACCESS, &o, 0, FALSE);
      o.Attributes = 0;
      sb = pNtCreateEvent(&b, EVENT_ALL_ACCESS, &o, 0, FALSE);
      SAY("Named/nt_empty_name_without_root", "openif=%08lX plain=%08lX", (unsigned long)sa, (unsigned long)sb);
      nm_shut(sa ? NULL : a, sb ? NULL : b, dir, NULL); }

    /* 互斥体两次建：第二次的「一开始就拿着」不算（文档「CreateMutexW」）；信号量第二次的计数、上限不算 */
    nm_name(n, L"", me, L"m1");
    h1 = CreateMutexW(NULL, TRUE, n); e1 = GetLastError();
    h2 = CreateMutexW(NULL, TRUE, n); e2 = GetLastError();
    { BOOL r1 = h1 ? ReleaseMutex(h1) : FALSE, r2 = h2 ? ReleaseMutex(h2) : FALSE; DWORD e = GetLastError();
      h3 = OpenMutexW(MUTEX_ALL_ACCESS, FALSE, n);
      SAY("Named/mutex_twice", "ok=%d first=%lu again=%lu release=%d release_again=%d err=%lu open=%d", h1 && h2, e1, e2, r1, r2, r2 ? 0 : e, h3 != NULL); }
    nm_shut(h1, h2, h3, NULL);
    nm_name(n, L"", me, L"s1");
    h1 = CreateSemaphoreW(NULL, 1, 5, n); e1 = GetLastError();
    h2 = CreateSemaphoreW(NULL, 3, 9, n); e2 = GetLastError();
    h3 = OpenSemaphoreW(SEMAPHORE_MODIFY_STATE, FALSE, n);
    { BOOL r1 = h2 ? ReleaseSemaphore(h2, 1, &prev) : FALSE, r2 = h3 ? ReleaseSemaphore(h3, 4, &prev2) : FALSE; DWORD e = GetLastError();
      SAY("Named/semaphore_twice", "ok=%d first=%lu again=%lu release=%d prev=%ld too_many=%d err=%lu open=%d",
          h1 && h2, e1, e2, r1, prev, r2, r2 ? 0 : e, h3 != NULL); }
    nm_shut(h1, h2, h3, NULL);

    /* file mapping 两次建：第二次的大小不算；打开、看到同一块 */
    nm_name(n, L"", me, L"f1");
    h1 = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, n); e1 = GetLastError();
    h2 = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 8192, n); e2 = GetLastError();
    h3 = OpenFileMappingW(FILE_MAP_READ, FALSE, n);
    { char *p = h1 ? MapViewOfFile(h1, FILE_MAP_WRITE, 0, 0, 0) : NULL, *q = h3 ? MapViewOfFile(h3, FILE_MAP_READ, 0, 0, 0) : NULL;
      MEMORY_BASIC_INFORMATION mb; SIZE_T size = 0;
      if (p) memcpy(p, "abc", 4);
      if (q && VirtualQuery(q, &mb, sizeof(mb))) size = mb.RegionSize;
      SAY("Named/mapping_twice", "ok=%d first=%lu again=%lu open=%d same=%d size=%lX", h1 && h2, e1, e2, h3 != NULL, p && q && !memcmp(q, "abc", 4), (unsigned long)size);
      if (p) UnmapViewOfFile(p);
      if (q) UnmapViewOfFile(q); }
    nm_shut(h1, h2, h3, NULL);
    nm_name(n, L"", me, L"f1");
    h1 = OpenFileMappingW(FILE_MAP_READ, FALSE, n);
    SAY("Named/mapping_gone", "ok=%d err=%lu", h1 != NULL, h1 ? 0 : GetLastError());
    if (h1) CloseHandle(h1);

    /* 跨进程：子进程开父进程的事件触发它；开了等它，父进程过一会儿触发；再建一次答 ERROR_ALREADY_EXISTS */
    nm_name(n, L"", me, L"ev");
    h1 = CreateEventW(NULL, TRUE, FALSE, n);
    code = nm_spawn(1, NULL);
    SAY("Named/xp_set_event", "child=%lX seen=%lX", code, h1 ? WaitForSingleObject(h1, 0) : 0xffff);
    if (h1) ResetEvent(h1);
    if (!nm_spawn(2, &h2)) {
        DWORD c = 0, early = WaitForSingleObject(h2, 300);
        SetEvent(h1);
        if (WaitForSingleObject(h2, NM_WAIT * 2) != WAIT_OBJECT_0) TerminateProcess(h2, 0x7300);
        GetExitCodeProcess(h2, &c);
        SAY("Named/xp_wait_event", "early=%lX child=%lX", early, c);
        CloseHandle(h2);
    } else SAY("Named/xp_wait_event", "setup=child");
    code = nm_spawn(3, NULL);
    SAY("Named/xp_create_exists", "child=%lX", code);
    if (h1) CloseHandle(h1);

    /* 防开两个：父进程有这个名字的互斥体时子进程建答 183，父进程关了以后答 0 */
    nm_name(n, L"", me, L"single");
    h1 = CreateMutexW(NULL, FALSE, n);
    code = nm_spawn(4, NULL);
    if (h1) CloseHandle(h1);
    SAY("Named/xp_single_instance", "while_open=%lX after_close=%lX", code, nm_spawn(4, NULL));

    /* 拿着互斥体的进程退出了、被结束了：等它的答 WAIT_ABANDONED，拿到了，放得了 */
    nm_name(n, L"", me, L"mx");
    h1 = CreateMutexW(NULL, FALSE, n);
    code = nm_spawn(5, NULL);
    { DWORD w = h1 ? WaitForSingleObject(h1, 0) : 0xffff; BOOL r = h1 ? ReleaseMutex(h1) : FALSE;
      SAY("Named/xp_abandoned_exit", "child=%lX wait=%lX release=%d", code, w, r); }
    nm_name(m, L"", me, L"ready");
    h3 = CreateEventW(NULL, TRUE, FALSE, m);
    if (h1 && h3 && !nm_spawn(6, &h2)) {
        int k = nm_kill_after_ready(h2, h3); DWORD w = WaitForSingleObject(h1, 0); BOOL r = ReleaseMutex(h1);
        SAY("Named/xp_abandoned_kill", "ready=%d gone=%d wait=%lX release=%d", k & 1, k >> 1, w, r);
        CloseHandle(h2);
    } else SAY("Named/xp_abandoned_kill", "setup=child");
    if (h1) CloseHandle(h1);

    /* 父进程拿着互斥体，子进程等；父进程放了子进程等到 */
    nm_name(n, L"", me, L"mx2");
    h1 = CreateMutexW(NULL, TRUE, n);
    if (h1 && !nm_spawn(11, &h2)) {
        DWORD c = 0, early = WaitForSingleObject(h2, 300);
        ReleaseMutex(h1);
        if (WaitForSingleObject(h2, NM_WAIT * 2) != WAIT_OBJECT_0) TerminateProcess(h2, 0x7300);
        GetExitCodeProcess(h2, &c);
        SAY("Named/xp_mutex_wait", "early=%lX child=%lX mine=%lX", early, c, WaitForSingleObject(h1, 0));
        ReleaseMutex(h1);
        CloseHandle(h2);
    } else SAY("Named/xp_mutex_wait", "setup=child");
    if (h1) CloseHandle(h1);

    /* 信号量：子进程放两个，父进程拿得到两次，第三次超时 */
    nm_name(n, L"", me, L"sem");
    h1 = CreateSemaphoreW(NULL, 0, 2, n);
    code = nm_spawn(7, NULL);
    if (h1) {
        DWORD a = WaitForSingleObject(h1, 0), b = WaitForSingleObject(h1, 0), c = WaitForSingleObject(h1, 0);
        SAY("Named/xp_semaphore", "child=%lX takes=%lX,%lX,%lX", code, a, b, c);
        CloseHandle(h1);
    } else SAY("Named/xp_semaphore", "setup=create");

    /* file mapping：父进程写 hello，子进程读到、在 16 处写 world，父进程看得到 */
    nm_name(n, L"", me, L"map");
    h1 = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, n);
    { char *p = h1 ? MapViewOfFile(h1, FILE_MAP_WRITE, 0, 0, 0) : NULL;
      if (p) memcpy(p, "hello", 6);
      code = nm_spawn(8, NULL);
      SAY("Named/xp_mapping", "child=%lX back=%d", code, p && !memcmp(p + 16, "world", 6));
      if (p) UnmapViewOfFile(p); }
    if (h1) CloseHandle(h1);

    /* 子进程建了就退出：名字跟着没了；子进程建的，父进程开着，子进程被结束了：还在、还是触发的 */
    code = nm_spawn(9, NULL);
    nm_name(n, L"", me, L"left");
    h1 = OpenEventW(SYNCHRONIZE, FALSE, n);
    SAY("Named/xp_gone_after_exit", "child=%lX ok=%d err=%lu", code, h1 != NULL, h1 ? 0 : GetLastError());
    if (h1) CloseHandle(h1);
    nm_name(n, L"", me, L"kept");
    if (h3) ResetEvent(h3);
    if (h3 && !nm_spawn(10, &h2)) {
        HANDLE both[2] = { h3, h2 }; int seen = WaitForMultipleObjects(2, both, FALSE, NM_WAIT * 2) == WAIT_OBJECT_0;
        h1 = OpenEventW(SYNCHRONIZE, FALSE, n);
        TerminateProcess(h2, 0x7300);
        { int gone = WaitForSingleObject(h2, NM_WAIT * 2) == WAIT_OBJECT_0; DWORD w = h1 ? WaitForSingleObject(h1, 0) : 0xffff;
          h4 = OpenEventW(SYNCHRONIZE, FALSE, n);
          SAY("Named/xp_kept_after_kill", "ready=%d open=%d gone=%d wait=%lX again=%d", seen, h1 != NULL, gone, w, h4 != NULL); }
        nm_shut(h1, h4, NULL, NULL);
        CloseHandle(h2);
    } else SAY("Named/xp_kept_after_kill", "setup=child");
    if (h3) CloseHandle(h3);

    /* Local\ 和 Global\ 跨进程：父进程在会话里建一个、在 Global\ 建一个，子进程答找得到哪几种（1 Local\，2 Global\，4 不带前缀找 Global\ 的） */
    nm_name(n, L"", me, L"loc");
    h1 = CreateEventW(NULL, TRUE, FALSE, n);
    nm_name(n, L"Global\\", me, L"glob");
    h2 = CreateEventW(NULL, TRUE, FALSE, n);
    SAY("Named/xp_local_global", "child=%lX", h1 && h2 ? nm_spawn(12, NULL) : -9L);
    nm_shut(h1, h2, NULL, NULL);
}
