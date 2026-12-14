/* SPDX-License-Identifier: MIT
 * 开子进程的题（第四十批，ADR 0209）。经公开的 CreateProcessW 开探针自己，子进程把看到的东西放进退出码，
 * 父进程只报状态码和「对不对得上」，不报路径、进程号、句柄号、耗时。
 * 底座要靠 NtCreateUserProcess 答这些题；这里不推断真 Windows 内部走了哪些调用。
 * 依据：文档「CreateProcessW function」「Process Creation Flags」「Changing Environment Variables」「GetExitCodeProcess function」
 * 「WaitForSingleObject function」「GetProcessId」「GetThreadId」「GetProcessIdOfThread」「ResumeThread」「CompareObjectHandles」
 * 「Inheritance (Handles)」。题的设计参照 Codex T-203 的题稿，代码自己写。
 * 只放在 probe.c 里（single.c 那边的底座测试不开进程）。 */

#define SPAWN_WAIT 15000

/* 子进程这边（命令行第二段是 spawn）：照第三段做，结果放进退出码 */
static int spawn_child(int argc, WCHAR **argv)
{
    const WCHAR *mode = argv[2], *line = GetCommandLineW(), *tail = L" spawn line \"two words\" \x96ea \"\"";
    WCHAR value[64], here[MAX_PATH * 2];
    int bits = 0; size_t n = wcslen(line), m = wcslen(tail);

    if (!wcscmp(mode, L"return")) return 0x12345600;
    if (!wcscmp(mode, L"id")) return (int)GetCurrentProcessId();
    if (!wcscmp(mode, L"line")) { /* 参数原样到了没有：带空格的、中文的、空的；整条命令行的后半段一字不差 */
        if (argc == 6 && !wcscmp(argv[3], L"two words")) bits |= 1;
        if (argc == 6 && !wcscmp(argv[4], L"\x96ea")) bits |= 2;
        if (argc == 6 && !argv[5][0]) bits |= 4;
        if (n >= m && !wcscmp(line + n - m, tail)) bits |= 8;
        return 0x2300 | bits;
    }
    if (!wcscmp(mode, L"app")) { /* 给了应用名时，命令行是不是原样的（第一段不换成应用名） */
        if (!wcscmp(argv[0], L"alias")) bits |= 1;
        if (!wcscmp(line, L"alias spawn app")) bits |= 2;
        return 0x2400 | bits;
    }
    if (!wcscmp(mode, L"env") || !wcscmp(mode, L"inherit_env")) { /* 看得见哪几个变量 */
        if (GetEnvironmentVariableW(L"KEAINIE_SPAWN", value, 64) && !wcscmp(value, L"\x96ea")) bits |= 1;
        if (GetEnvironmentVariableW(L"KEAINIE_ONLY", value, 64) && !wcscmp(value, L"1")) bits |= 2;
        if (GetEnvironmentVariableW(L"KEAINIE_PARENT", value, 64) && !wcscmp(value, L"1")) bits |= 4;
        return (!wcscmp(mode, L"env") ? 0x2500 : 0x2600) | bits;
    }
    if (!wcscmp(mode, L"dir") && argc == 4) { /* 当前目录是不是父进程说的那个 */
        GetCurrentDirectoryW(MAX_PATH * 2, here);
        return 0x2700 | (!_wcsicmp(here, argv[3]) ? 1 : 0);
    }
    if (!wcscmp(mode, L"wait") && argc == 4) { /* 等父进程放行：等到了答 23456700，等不到或开不了答 3 */
        HANDLE go = OpenEventW(SYNCHRONIZE, FALSE, argv[3]);
        return go && WaitForSingleObject(go, 12000) == WAIT_OBJECT_0 ? 0x23456700 : 3;
    }
    if (!wcscmp(mode, L"inherit") && argc == 6) {
        /* 父进程那两个号码在这里是不是同一个事件：第一个可继承，第二个不可。先看这两个号码在这里有没有东西，再自己开一个比：
         * 反过来的话，自己开的那个可能正好拿到父进程那个号码，就分不出来了。1、2：两个号码各自是不是那个事件；4：第一个还带着可继承的标志 */
        BOOL (WINAPI *same)(HANDLE, HANDLE) = (void *)GetProcAddress(GetModuleHandleW(L"kernelbase.dll"), "CompareObjectHandles");
        /* 句柄的值只有低 32 位有用（文档「Interprocess Communication Between 32-bit and 64-bit Applications」） */
        HANDLE a = (HANDLE)(ULONG_PTR)wcstoul(argv[3], NULL, 16), b = (HANDLE)(ULONG_PTR)wcstoul(argv[4], NULL, 16), own;
        DWORD fa = 0, fb = 0; BOOL has_a = GetHandleInformation(a, &fa), has_b = GetHandleInformation(b, &fb);
        own = OpenEventW(SYNCHRONIZE, FALSE, argv[5]);
        if (!same || !own) return 0x29F0;
        return 0x2900 | (has_a && same(a, own) ? 1 : 0) | (has_b && same(b, own) ? 2 : 0) | (has_a && fa & HANDLE_FLAG_INHERIT ? 4 : 0);
    }
    if (!wcscmp(mode, L"stdio") && argc == 6) {
        /* 标准输入、输出、错误交给子进程（第四十二批）：三个号码是不是父进程放进 STARTUPINFO 的那三个（1、2、4）；
         * 一个字节一个字节读标准输入到头，读到几个放在 4..7（满 15 停）；最后一次读：0 成功读到 0 个，1 失败且是 ERROR_BROKEN_PIPE，
         * 2 失败别的错，3 没读到头，放在 8..9；读到的倒过来一个字节一个字节写到输出，都成了是 10；错误写一个 e，成了是 11 */
        HANDLE in = GetStdHandle(STD_INPUT_HANDLE), out = GetStdHandle(STD_OUTPUT_HANDLE), err = GetStdHandle(STD_ERROR_HANDLE);
        char got[16]; DWORD n, total = 0, done; int end = 3, out_ok = 1, i;
        if (in == (HANDLE)(ULONG_PTR)wcstoul(argv[3], NULL, 16)) bits |= 1;
        if (out == (HANDLE)(ULONG_PTR)wcstoul(argv[4], NULL, 16)) bits |= 2;
        if (err == (HANDLE)(ULONG_PTR)wcstoul(argv[5], NULL, 16)) bits |= 4;
        while (total < 15) {
            n = 0;
            if (!ReadFile(in, got + total, 1, &n, NULL)) { end = GetLastError() == ERROR_BROKEN_PIPE ? 1 : 2; break; }
            if (!n) { end = 0; break; }
            total += n;
        }
        for (i = (int)total - 1; i >= 0; i--) if (!WriteFile(out, got + i, 1, &done, NULL) || done != 1) out_ok = 0;
        bits |= (int)total << 4 | end << 8 | out_ok << 10;
        if (WriteFile(err, "e", 1, &done, NULL) && done == 1) bits |= 1 << 11;
        return 0x3B000000 | bits;
    }
    return 2;
}

static ULONG spawn_end(PROCESS_INFORMATION *pi);

/* 把管道里现在有的读出来（最多 7 个字节，一个一个读）；读之前先看有没有，不会去等一个还连着的空管道。
 * 读完以后管道怎样：broken（对面都关了，失败且是 ERROR_BROKEN_PIPE）、alive（还连着、空的）、别的错误号 */
static const char *spawn_drain(HANDLE h, char *buf, char *state)
{
    DWORD avail, done; int n = 0;
    for (;;) {
        avail = 0;
        if (!PeekNamedPipe(h, NULL, 0, NULL, &avail, NULL)) {
            DWORD e = GetLastError();
            if (e == ERROR_BROKEN_PIPE) strcpy(state, "broken"); else sprintf(state, "e%lu", (unsigned long)e);
            break;
        }
        if (!avail || n == 7) { strcpy(state, avail ? "more" : "alive"); break; }
        done = 0;
        if (!ReadFile(h, buf + n, 1, &done, NULL) || done != 1) { sprintf(state, "read_e%lu", (unsigned long)GetLastError()); break; }
        n++;
    }
    if (!n) buf[n++] = '-';
    buf[n] = 0;
    return buf;
}

/* 管道断了以后再读一次：BOOL 和错误号（不会等：只在 spawn_drain 说 broken 以后读） */
static const char *spawn_read_end(HANDLE h, char *out)
{
    char c; DWORD done = 0;
    if (ReadFile(h, &c, 1, &done, NULL)) sprintf(out, "ok%lu", (unsigned long)done);
    else sprintf(out, "e%lu", (unsigned long)GetLastError());
    return out;
}

/* 标准输入输出交给子进程（第四十二批，Codex T-228 的题稿，代码自己写）。三根匿名管道，只有交给子进程的那三端可继承，
 * STARTF_USESTDHANDLES，继承总开关开（文档「STARTUPINFOW」「Pipe Handle Inheritance」「CreatePipe」「PeekNamedPipe」）。
 * feed：往标准输入写 ba 再关；hold：父进程留着自己的输出写端，子进程走了以后输出还连着，写一个 h 读回来，再关掉看它断。 */
static void spawn_stdio(const char *id, int feed, int hold)
{
    SECURITY_ATTRIBUTES sa; HANDLE in_r = NULL, in_w = NULL, out_r = NULL, out_w = NULL, err_r = NULL, err_w = NULL;
    STARTUPINFOW si; PROCESS_INFORMATION pi; WCHAR exe[MAX_PATH], line[MAX_PATH * 3];
    char out[8], err[8], out_state[16], err_state[16], again[16], back[4] = "-", after[16] = "-"; DWORD done; ULONG code;

    sa.nLength = sizeof(sa); sa.lpSecurityDescriptor = NULL; sa.bInheritHandle = FALSE;
    if (!CreatePipe(&in_r, &in_w, &sa, 0) || !CreatePipe(&out_r, &out_w, &sa, 0) || !CreatePipe(&err_r, &err_w, &sa, 0)
        || !SetHandleInformation(in_r, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)
        || !SetHandleInformation(out_w, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)
        || !SetHandleInformation(err_w, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT)) {
        SAY(id, "setup=0 error=%lu", (unsigned long)GetLastError());
        goto done;
    }
    memset(&si, 0, sizeof(si)); si.cb = sizeof(si); si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdInput = in_r; si.hStdOutput = out_w; si.hStdError = err_w;
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    swprintf(line, MAX_PATH * 3, L"\"%ls\" spawn stdio %lx %lx %lx", exe, (unsigned long)(ULONG_PTR)in_r,
             (unsigned long)(ULONG_PTR)out_w, (unsigned long)(ULONG_PTR)err_w);
    if (!CreateProcessW(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) {
        SAY(id, "created=0 error=%lu", (unsigned long)GetLastError());
        goto done;
    }
    CloseHandle(in_r); in_r = NULL; CloseHandle(err_w); err_w = NULL;
    if (!hold) { CloseHandle(out_w); out_w = NULL; }
    if (feed) WriteFile(in_w, "ba", 2, &done, NULL);
    CloseHandle(in_w); in_w = NULL;
    code = spawn_end(&pi);
    spawn_drain(out_r, out, out_state);
    spawn_drain(err_r, err, err_state);
    if (hold && out_w && !strcmp(out_state, "alive")) {
        /* 还连着：自己写一个 h 读回来，再关掉写端看它断 */
        char h[8], state[16];
        WriteFile(out_w, "h", 1, &done, NULL);
        spawn_drain(out_r, h, state); back[0] = h[0]; back[1] = 0;
        CloseHandle(out_w); out_w = NULL;
        spawn_drain(out_r, h, after);
    }
    strcpy(again, "-");
    if (!strcmp(hold ? after : out_state, "broken")) spawn_read_end(out_r, again);
    SAY(id, "exit=%lx out=%s %s err=%s %s kept=%s after=%s again=%s", (unsigned long)code, out, out_state, err, err_state, back, after, again);
done:
    if (in_r) CloseHandle(in_r);
    if (in_w) CloseHandle(in_w);
    if (out_r) CloseHandle(out_r);
    if (out_w) CloseHandle(out_w);
    if (err_r) CloseHandle(err_r);
    if (err_w) CloseHandle(err_w);
}

/* 父进程这边：开探针自己。app 是 NULL 时命令行是「"探针路径" spawn <rest>」，否则命令行就是 rest。成了返回 1，两个句柄都在 pi 里 */
static int spawn(const WCHAR *app, const WCHAR *rest, BOOL inherit, DWORD flags, void *env, const WCHAR *cwd, PROCESS_INFORMATION *pi)
{
    WCHAR exe[MAX_PATH], line[MAX_PATH * 6]; STARTUPINFOW si;

    memset(&si, 0, sizeof(si)); si.cb = sizeof(si); memset(pi, 0, sizeof(*pi));
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    if (app) swprintf(line, MAX_PATH * 6, L"%ls", rest);
    else swprintf(line, MAX_PATH * 6, L"\"%ls\" spawn %ls", exe, rest);
    return CreateProcessW(app, line, NULL, NULL, inherit, flags, env, cwd, &si, pi) != 0;
}

/* 等子进程退出，拿退出码，关两个句柄。等不到就结束它（自己开的），答 DEAD */
static ULONG spawn_end(PROCESS_INFORMATION *pi)
{
    DWORD code = 0xDEAD;
    if (WaitForSingleObject(pi->hProcess, SPAWN_WAIT) != WAIT_OBJECT_0) {
        TerminateProcess(pi->hProcess, 0xDEAD); WaitForSingleObject(pi->hProcess, SPAWN_WAIT);
    }
    else GetExitCodeProcess(pi->hProcess, &code);
    CloseHandle(pi->hThread); CloseHandle(pi->hProcess);
    return code;
}

/* 开了就只答退出码；开不了答 created=0 和错误号，别的都不碰 */
static void spawn_ask(const char *id, const WCHAR *rest, BOOL inherit, DWORD flags, void *env, const WCHAR *cwd)
{
    PROCESS_INFORMATION pi;
    if (spawn(NULL, rest, inherit, flags, env, cwd, &pi)) SAY(id, "exit=%lx", (unsigned long)spawn_end(&pi));
    else SAY(id, "created=0 error=%lu", (unsigned long)GetLastError());
}

static void q_spawn(void)
{
    PROCESS_INFORMATION pi; WCHAR rest[MAX_PATH * 4], name[64], exe[MAX_PATH], here[MAX_PATH * 2];
    static WCHAR env[] = L"KEAINIE_SPAWN=\x96ea\0KEAINIE_ONLY=1\0";
    HANDLE go, kept, other; SECURITY_ATTRIBUTES sa; DWORD code, w1, w2, w3, r; ULONG ended;

    GetModuleFileNameW(NULL, exe, MAX_PATH);
    if (spawn(NULL, L"return", FALSE, 0, NULL, NULL, &pi)) {
        r = WaitForSingleObject(pi.hProcess, SPAWN_WAIT);
        SAY("CreateProcess/return", "wait=%lx exit=%lx", (unsigned long)r, (unsigned long)spawn_end(&pi));
    } else SAY("CreateProcess/return", "created=0 error=%lu", (unsigned long)GetLastError());
    spawn_ask("CreateProcess/command_line", L"line \"two words\" \x96ea \"\"", FALSE, 0, NULL, NULL);
    if (spawn(exe, L"alias spawn app", FALSE, 0, NULL, NULL, &pi)) SAY("CreateProcess/app_name", "exit=%lx", (unsigned long)spawn_end(&pi));
    else SAY("CreateProcess/app_name", "created=0 error=%lu", (unsigned long)GetLastError());

    /* 父进程自己有 KEAINIE_PARENT：给了环境块就只看得见块里的；不给就照父进程的 */
    SetEnvironmentVariableW(L"KEAINIE_PARENT", L"1");
    spawn_ask("CreateProcess/environment", L"env", FALSE, CREATE_UNICODE_ENVIRONMENT, env, NULL);
    spawn_ask("CreateProcess/inherit_environment", L"inherit_env", FALSE, 0, NULL, NULL);
    SetEnvironmentVariableW(L"KEAINIE_PARENT", NULL);

    swprintf(rest, MAX_PATH * 4, L"dir \"%ls\"", dir);
    spawn_ask("CreateProcess/directory", rest, FALSE, 0, NULL, dir);
    GetCurrentDirectoryW(MAX_PATH * 2, here);
    swprintf(rest, MAX_PATH * 4, L"dir \"%ls\"", here);
    spawn_ask("CreateProcess/default_directory", rest, FALSE, 0, NULL, NULL);
    spawn_ask("CreateProcess/bad_directory", L"return", FALSE, 0, NULL, exe); /* 当前目录给的是个文件 */
    swprintf(rest, MAX_PATH * 4, L"%ls\\keainie-missing.exe", dir);
    if (spawn(rest, L"keainie-missing spawn return", FALSE, 0, NULL, NULL, &pi)) SAY("CreateProcess/missing_exe", "exit=%lx", (unsigned long)spawn_end(&pi));
    else SAY("CreateProcess/missing_exe", "created=0 error=%lu", (unsigned long)GetLastError());

    /* 几个号码对不对得上：进程号、线程号、线程属于哪个进程、子进程自己说的进程号；进程号是不是 4 的倍数 */
    if (spawn(NULL, L"id", FALSE, 0, NULL, NULL, &pi)) {
        int process = GetProcessId(pi.hProcess) == pi.dwProcessId, thread = GetThreadId(pi.hThread) == pi.dwThreadId;
        int owner = GetProcessIdOfThread(pi.hThread) == pi.dwProcessId, four = pi.dwProcessId && pi.dwProcessId % 4 == 0;
        DWORD id = pi.dwProcessId;
        ended = spawn_end(&pi);
        SAY("CreateProcess/ids", "process=%d thread=%d owner=%d child=%d four=%d", process, thread, owner, ended == id, four);
    } else SAY("CreateProcess/ids", "created=0 error=%lu", (unsigned long)GetLastError());

    /* 放行以前：还在跑（退出码 103），等进程、等主线程都超时（102）；放行以后：等到（0）、完整的退出码，再等一次还是 0，主线程也一样 */
    swprintf(name, 64, L"Local\\KeainieAnswersSpawn-%lu", (unsigned long)GetCurrentProcessId());
    go = CreateEventW(NULL, TRUE, FALSE, name);
    swprintf(rest, MAX_PATH * 4, L"wait %ls", name);
    if (go && spawn(NULL, rest, FALSE, 0, NULL, NULL, &pi)) {
        code = 0; GetExitCodeProcess(pi.hProcess, &code);
        w1 = WaitForSingleObject(pi.hProcess, 0); w2 = WaitForSingleObject(pi.hThread, 0);
        SAY("CreateProcess/still_active", "exit=%lx process=%lx thread=%lx", (unsigned long)code, (unsigned long)w1, (unsigned long)w2);
        SetEvent(go);
        w1 = WaitForSingleObject(pi.hProcess, SPAWN_WAIT); code = 0; GetExitCodeProcess(pi.hProcess, &code);
        w2 = WaitForSingleObject(pi.hProcess, 0); w3 = WaitForSingleObject(pi.hThread, SPAWN_WAIT);
        { DWORD thread_code = 0; GetExitCodeThread(pi.hThread, &thread_code);
          SAY("CreateProcess/after_exit", "wait=%lx exit=%lx again=%lx thread_wait=%lx thread_exit=%lx", (unsigned long)w1, (unsigned long)code,
              (unsigned long)w2, (unsigned long)w3, (unsigned long)thread_code); }
        spawn_end(&pi);
    } else {
        SAY("CreateProcess/still_active", "created=0 error=%lu", (unsigned long)GetLastError());
        SAY("CreateProcess/after_exit", "created=0");
    }
    if (go) CloseHandle(go);

    /* 先挂着开：还在跑、等不到；ResumeThread 答原来挂了几次，然后正常跑完 */
    if (spawn(NULL, L"return", FALSE, CREATE_SUSPENDED, NULL, NULL, &pi)) {
        code = 0; GetExitCodeProcess(pi.hProcess, &code); w1 = WaitForSingleObject(pi.hProcess, 0);
        r = ResumeThread(pi.hThread);
        w2 = WaitForSingleObject(pi.hProcess, SPAWN_WAIT);
        SAY("CreateProcess/suspended", "before=%lx wait=%lx resume=%lx after=%lx exit=%lx", (unsigned long)code, (unsigned long)w1,
            (unsigned long)r, (unsigned long)w2, (unsigned long)spawn_end(&pi));
    } else SAY("CreateProcess/suspended", "created=0 error=%lu", (unsigned long)GetLastError());

    /* 继承：同一个命名事件两个句柄，一个可继承、一个不可；继承总开关开、关各问一次 */
    swprintf(name, 64, L"Local\\KeainieAnswersInherit-%lu", (unsigned long)GetCurrentProcessId());
    sa.nLength = sizeof(sa); sa.lpSecurityDescriptor = NULL; sa.bInheritHandle = TRUE;
    kept = CreateEventW(&sa, TRUE, FALSE, name); other = NULL;
    if (kept) DuplicateHandle(GetCurrentProcess(), kept, GetCurrentProcess(), &other, 0, FALSE, DUPLICATE_SAME_ACCESS);
    if (kept && other) {
        swprintf(rest, MAX_PATH * 4, L"inherit %lx %lx %ls", (unsigned long)(ULONG_PTR)kept, (unsigned long)(ULONG_PTR)other, name);
        spawn_ask("CreateProcess/inherit_on", rest, TRUE, 0, NULL, NULL);
        spawn_ask("CreateProcess/inherit_off", rest, FALSE, 0, NULL, NULL);
    } else { SAY("CreateProcess/inherit_on", "no_event"); SAY("CreateProcess/inherit_off", "no_event"); }
    if (other) CloseHandle(other);
    if (kept) CloseHandle(kept);

    /* 第四十二批：标准输入输出交给子进程 */
    spawn_stdio("CreateProcess/stdio_roundtrip", 1, 0);
    spawn_stdio("CreateProcess/stdio_empty", 0, 0);
    spawn_stdio("CreateProcess/stdio_hold", 1, 1);
}
