/* SPDX-License-Identifier: MIT
 * 不给地址要内存，给在多低的地方（文档「VirtualAlloc」「/HIGHENTROPYVA」「/LARGEADDRESSAWARE」「PE Format」的 DLL Characteristics）：
 * exe 头里没写 HIGH_ENTROPY_VA 的 64 位程序，自下而上给的地址都在低处——有的程序把指针当 32 位的存，靠的就是这个。
 * 把自己拷三份、改头里那两个字，各跑一遍，问栈、堆、VirtualAlloc、映射、线程栈、dll、exe 在哪一段：2G 以下、4G 以下、更高（真 Windows 写了的给在 1 TB 上下和最高处，没写的 4G 放满了接着往上）。
 * 子进程靠构造函数认（命令行里有 --low-child），window.c 的 main 只要调 probe_lowmem()。 */
static const char *lowmem_where(const void *p)
{
    ULONGLONG a = (ULONGLONG)(ULONG_PTR)p;
    return !a ? "none" : a < 0x80000000ULL ? "2G" : a < 0x100000000ULL ? "4G" : "more";
}

static DWORD WINAPI lowmem_thread(void *out) { int here; *(const char **)out = lowmem_where(&here); return 0; }

static __attribute__((constructor)) void lowmem_child(void)
{
    const char *stack = NULL; char *a, *b, *big[6]; int i, up; HANDLE h, t; void *view; BYTE here;
    if (!wcsstr(GetCommandLineW(), L"--low-child")) return;
    a = VirtualAlloc(NULL, 0x10000, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE); b = VirtualAlloc(NULL, 0x10000, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE); up = b > a;
    printf("small=%s,%s up=%d", lowmem_where(a), lowmem_where(b), up);
    printf(" mb=%s", lowmem_where(VirtualAlloc(NULL, 0x100000, MEM_RESERVE, PAGE_READWRITE)));
    printf(" down=%s", lowmem_where(VirtualAlloc(NULL, 0x10000, MEM_RESERVE | MEM_TOP_DOWN, PAGE_READWRITE)));
    printf(" heap=%s", lowmem_where(HeapAlloc(GetProcessHeap(), 0, 100))); printf(" large=%s", lowmem_where(HeapAlloc(GetProcessHeap(), 0, 0x200000)));
    h = HeapCreate(0, 0, 0); printf(" own=%s", lowmem_where(HeapAlloc(h, 0, 100)));
    h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x20000, NULL); view = MapViewOfFile(h, FILE_MAP_WRITE, 0, 0, 0); printf(" view=%s", lowmem_where(view));
    printf(" stack=%s", lowmem_where(&here)); t = CreateThread(NULL, 0, lowmem_thread, &stack, 0, NULL); WaitForSingleObject(t, 5000); printf(" thread=%s", stack ? stack : "?");
    printf(" dll=%s", lowmem_where(LoadLibraryW(L"version.dll"))); printf(" exe=%s", lowmem_where(GetModuleHandleW(NULL))); printf(" ntdll=%s", lowmem_where(GetModuleHandleW(L"ntdll.dll")));
    printf(" teb=%s", lowmem_where(NtCurrentTeb()));
    for (i = 0; i < 6; i++) big[i] = VirtualAlloc(NULL, 0x40000000, MEM_RESERVE, PAGE_READWRITE);
    printf(" gb="); for (i = 0; i < 6; i++) printf("%s%s", lowmem_where(big[i]), i < 5 ? "," : "");
    a = VirtualAlloc(NULL, 0x10000, MEM_RESERVE, PAGE_READWRITE); printf(" then=%s", lowmem_where(a)); fflush(stdout);
    ExitProcess(0);
}

static void probe_lowmem(void)
{
    static const struct { const char *id; WORD set, clear, file_clear; } ways[] = {{"entropy", 0x60, 0, 0}, {"plain", 0x40, 0x20, 0}, {"fixed", 0, 0x60, 0}, {"small", 0x40, 0x20, 0x20}};
    WCHAR self[MAX_PATH], dir[MAX_PATH], path[MAX_PATH], line[MAX_PATH + 40]; int k, i; HANDLE f; BYTE head[1024]; DWORD got;
    GetModuleFileNameW(NULL, self, MAX_PATH); GetTempPathW(MAX_PATH, dir);
    for (k = 0; k < 4; k++) {
        swprintf(path, MAX_PATH, L"%lslow%d-%lu.exe", dir, k, GetCurrentProcessId()); CopyFileW(self, path, FALSE);
        f = CreateFileW(path, GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); ReadFile(f, head, sizeof head, &got, NULL);
        i = *(LONG *)(head + 60); *(WORD *)(head + i + 22) &= ~ways[k].file_clear; *(WORD *)(head + i + 24 + 70) = (*(WORD *)(head + i + 24 + 70) & ~ways[k].clear) | ways[k].set;
        SetFilePointer(f, 0, NULL, FILE_BEGIN); WriteFile(f, head, got, &got, NULL); CloseHandle(f);
        for (i = 0; i < 2; i++) {
            char text[2048]; int n = 0; HANDLE r, w; SECURITY_ATTRIBUTES sa = {sizeof sa, NULL, TRUE}; STARTUPINFOW si; PROCESS_INFORMATION pi; BOOL ok;
            memset(&si, 0, sizeof si); memset(&pi, 0, sizeof pi); si.cb = sizeof si; CreatePipe(&r, &w, &sa, 0); SetHandleInformation(r, HANDLE_FLAG_INHERIT, 0);
            si.dwFlags = STARTF_USESTDHANDLES; si.hStdOutput = si.hStdError = w; swprintf(line, MAX_PATH + 40, L"\"%ls\" --low-child", path);
            ok = CreateProcessW(path, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi); CloseHandle(w);
            while (ok && n < (int)sizeof text - 1 && ReadFile(r, text + n, sizeof text - 1 - n, &got, NULL) && got) n += got;
            text[n] = 0; if (ok) { WaitForSingleObject(pi.hProcess, 10000); GetExitCodeProcess(pi.hProcess, &got); CloseHandle(pi.hProcess); CloseHandle(pi.hThread); } CloseHandle(r);
            printf("Window/lowmem_%s_%d\tran=%d exit=%lX %s\n", ways[k].id, i, ok, got, text);
        }
        DeleteFileW(path);
    }
}
