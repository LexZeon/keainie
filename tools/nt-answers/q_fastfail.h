/* SPDX-License-Identifier: MIT
 * fail-fast：程序发现自己坏了、要立刻结束（ADR 0265；文档「__fastfail」「RaiseFailFastException」「WerSetFlags」）。整卷 q_hardlink2 后。
 * __fastfail 在 x86、x64 上是 int 0x29，代码放在 ecx。都在子进程 probe.exe fastfail <方式> 里做：子进程先装好向量化异常处理、
 * 顶层过滤函数、atexit，每被叫一次往标准输出打一个记号；父进程读回这些记号和退出码。
 * 子进程用 WerSetFlags 关掉错误报告的界面（文档「WerSetFlags」），免得 CI 上卡住；等 30 秒还没结束就结束它、退出码答 00000103。
 * 答案和机器、进程号、路径都无关。 */
static LONG WINAPI fastfail_vectored(EXCEPTION_POINTERS *e)
{
    printf("vectored:%08lX ", (unsigned long)e->ExceptionRecord->ExceptionCode);
    return EXCEPTION_CONTINUE_SEARCH;
}
static LONG WINAPI fastfail_filter(EXCEPTION_POINTERS *e)
{
    printf("filter:%08lX ", (unsigned long)e->ExceptionRecord->ExceptionCode);
    return EXCEPTION_EXECUTE_HANDLER;
}
static void fastfail_atexit(void) { printf("atexit "); }

/* 子进程：probe.exe fastfail int <代码> | raise | raise_record | raise_address */
static int fastfail_child(int argc, WCHAR **argv)
{
    HRESULT (WINAPI *wer)(DWORD) = (void *)GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "WerSetFlags");
    const WCHAR *how = argv[2];
    EXCEPTION_RECORD record;

    setvbuf(stdout, NULL, _IONBF, 0);
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    if (wer) wer(0x20); /* WER_FAULT_REPORTING_NO_UI */
    AddVectoredExceptionHandler(1, fastfail_vectored);
    SetUnhandledExceptionFilter(fastfail_filter);
    atexit(fastfail_atexit);
    printf("ready ");
    if (!wcscmp(how, L"int") && argc >= 4) {
        unsigned int code = (unsigned int)wcstoul(argv[3], NULL, 0);
#ifdef _MSC_VER
        __fastfail(code);
#else
        __asm__ __volatile__("int $0x29" : : "c"(code) : "memory");
#endif
    } else if (!wcscmp(how, L"raise")) {
        RaiseFailFastException(NULL, NULL, 0);
    } else if (!wcscmp(how, L"raise_record") || !wcscmp(how, L"raise_address")) {
        memset(&record, 0, sizeof(record));
        record.ExceptionCode = 0xE0000042;
        record.ExceptionFlags = EXCEPTION_NONCONTINUABLE;
        RaiseFailFastException(&record, NULL, !wcscmp(how, L"raise_address") ? FAIL_FAST_GENERATE_EXCEPTION_ADDRESS : 0);
    } else {
        /* 不认得的方式（比如 zsh 里没拆开的「int 7」整个当一个参数）：明说，别看着像没结束 */
        printf("unknown ");
    }
    printf("returned ");
    return 0x5a;
}

/* 开子进程 probe.exe fastfail <args>，读回它打的记号（去掉开头的 ready 和空白），答退出码；30 秒还没结束答 103 */
static ULONG fastfail_run(const WCHAR *args, char *seen, size_t size)
{
    WCHAR exe[MAX_PATH], line[MAX_PATH + 64]; STARTUPINFOW si; PROCESS_INFORMATION pi; SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, TRUE };
    HANDLE rd, wr; char buf[512]; DWORD n, code = 0xffffffff; size_t used = 0;

    seen[0] = 0;
    if (!CreatePipe(&rd, &wr, &sa, 0)) return 0xfffffffe;
    SetHandleInformation(rd, HANDLE_FLAG_INHERIT, 0);
    memset(&si, 0, sizeof(si)); si.cb = sizeof(si); si.dwFlags = STARTF_USESTDHANDLES;
    si.hStdOutput = wr; si.hStdError = GetStdHandle(STD_ERROR_HANDLE); si.hStdInput = GetStdHandle(STD_INPUT_HANDLE);
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    swprintf(line, MAX_PATH + 64, L"\"%ls\" fastfail %ls", exe, args);
    if (!CreateProcessW(NULL, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { CloseHandle(rd); CloseHandle(wr); return 0xffffffff; }
    CloseHandle(wr); CloseHandle(pi.hThread);
    while (ReadFile(rd, buf, sizeof(buf), &n, NULL) && n)
        for (DWORD i = 0; i < n && used + 1 < size; i++) seen[used++] = buf[i];
    seen[used] = 0;
    CloseHandle(rd);
    if (WaitForSingleObject(pi.hProcess, 30000) != WAIT_OBJECT_0) { TerminateProcess(pi.hProcess, 1); code = 103; }
    else GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hProcess);
    /* 去掉开头的 ready（子进程真起来了的记号）和末尾的空格；没有 ready 就原样留着，好看出没起来 */
    if (!strncmp(seen, "ready ", 6)) memmove(seen, seen + 6, strlen(seen + 6) + 1);
    for (used = strlen(seen); used && seen[used - 1] == ' '; ) seen[--used] = 0;
    if (!seen[0]) strcpy(seen, "none");
    return code;
}

static void q_fastfail(void)
{
    static const struct { const char *id; const WCHAR *args; } cases[] = {
        /* 文档里的几个代码：0 是 LEGACY_GS_VIOLATION，2 是 STACK_COOKIE_CHECK_FAILURE，7 是 FATAL_APP_EXIT；再来一个没定义的大数 */
        { "fastfail/int29_code0", L"int 0" },
        { "fastfail/int29_code2", L"int 2" },
        { "fastfail/int29_code7", L"int 7" },
        { "fastfail/int29_code_large", L"int 0x12345678" },
        { "fastfail/raise_null", L"raise" },
        { "fastfail/raise_record", L"raise_record" },
        { "fastfail/raise_record_address", L"raise_address" },
    };
    char seen[256];

    for (size_t i = 0; i < ARRAYSIZE(cases); i++) {
        ULONG code = fastfail_run(cases[i].args, seen, sizeof(seen));
        SAY(cases[i].id, "exit=%08lX seen=%s", (unsigned long)code, seen);
    }
}
