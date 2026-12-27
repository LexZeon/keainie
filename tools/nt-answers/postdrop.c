// SPDX-License-Identifier: MIT
// 文档「WM_DROPFILES」「DROPFILES」「PostMessageW」「SendMessageW」「DragQueryFileW」「DragFinish」。
// x86_64-w64-mingw32-gcc -O1 -Wall -static postdrop.c -o postdrop.exe -lshell32
// 每题单开进程。坏名单即使让 DragQueryFile 出错，也不影响下一题。只记是否相符，不印读到的字。
#include <windows.h>
#include <shlobj.h>
#include <stdio.h>

enum shape { NORMAL, SHORT_LIST, ONE_ZERO };
static const char *const shapes[] = {"ok", "short", "onezero"};
static const WCHAR wide_names[] = L"C:\\一 a.txt\0D:\\b.txt\0";
static const char ansi_names[] = "C:\\a a.txt\0D:\\b.txt\0";

// 文档「Sharing Files and Memory」。只在这里交换窗口号、题号和答案。名单必须从消息取得。
static struct record {
    int remote, send, wide, shape;
    HWND window;
    LONG ready, received, finished, done;
    LONG returned, alive;
    UINT count;
    BOOL match;
} *r;

static LONG read_flag(LONG *p) { return InterlockedCompareExchange(p, 0, 0); }

static LRESULT CALLBACK receive(HWND w, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg != WM_DROPFILES) return DefWindowProcW(w, msg, wp, lp);
    HDROP h = (HDROP)wp;
    WCHAR a[64] = {0}, b[64] = {0};
    InterlockedIncrement(&r->received);
    r->count = DragQueryFileW(h, ~0u, NULL, 0);
    r->match = r->count == 2 && DragQueryFileW(h, 0, a, 64) && DragQueryFileW(h, 1, b, 64)
        && !wcscmp(a, r->wide ? wide_names : L"C:\\a a.txt") && !wcscmp(b, L"D:\\b.txt");
    DragFinish(h);
    InterlockedExchange(&r->finished, 1);
    // 文档「WM_DROPFILES」要求返回 0。有没有送到另记。
    return 0;
}

static BOOL make_window(void) {
    WNDCLASSW wc = {.lpfnWndProc=receive, .hInstance=GetModuleHandleW(NULL), .lpszClassName=L"PostDrop"};
    if (!RegisterClassW(&wc)) return FALSE;
    r->window = CreateWindowExW(WS_EX_ACCEPTFILES, wc.lpszClassName, NULL, WS_POPUP,
                                0, 0, 1, 1, NULL, NULL, wc.hInstance, NULL);
    if (!r->window) return FALSE;
    InterlockedExchange(&r->ready, 1);
    return TRUE;
}

// 文档「GlobalSize」：实际分配可能更长。名单贴着末尾放，不让填充字节补成双零。
// short 把 pFiles 指到块末，剩下的长度连一个字符都不够。onezero 只去掉名单最后多的那个零。
static HGLOBAL make_drop(void) {
    SIZE_T unit = r->wide ? sizeof(WCHAR) : 1;
    SIZE_T n = r->wide ? sizeof(wide_names) : sizeof(ansi_names);
    if (r->shape == ONE_ZERO) n -= unit;
    HGLOBAL h = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, sizeof(DROPFILES) + n);
    if (!h) return NULL;
    SIZE_T size = GlobalSize(h);
    DROPFILES *d = GlobalLock(h);
    if (!d || size < sizeof(*d) + n) return NULL;
    d->fWide = r->wide;
    d->pFiles = (DWORD)(size - n);
    memcpy((BYTE *)d + d->pFiles, r->wide ? (const void *)wide_names : (const void *)ansi_names, n);
    if (r->shape == SHORT_LIST) d->pFiles = (DWORD)size;
    GlobalUnlock(h);
    return h;
}

static void pump(void) {
    MSG msg;
    if (PeekMessageW(&msg, NULL, 0, 0, PM_REMOVE)) DispatchMessageW(&msg);
    else MsgWaitForMultipleObjects(0, NULL, FALSE, 5, QS_ALLINPUT);
}

static int worker(BOOL receiver) {
    if (receiver || !r->remote) {
        if (!make_window()) return 2;
    }
    DWORD start = GetTickCount();
    if (receiver) {
        while (!read_flag(&r->done) && GetTickCount() - start < 1800) pump();
        return 0;
    }
    while (!read_flag(&r->ready) && GetTickCount() - start < 800) Sleep(1);
    if (!read_flag(&r->ready)) return 3;
    HGLOBAL h = make_drop();
    if (!h) return 4;
    if (r->send) r->returned = (LONG)SendMessageW(r->window, WM_DROPFILES, (WPARAM)h, 0);
    else r->returned = PostMessageW(r->window, WM_DROPFILES, (WPARAM)h, 0);
    start = GetTickCount();
    while (!read_flag(&r->finished) && GetTickCount() - start < 400) pump();
    // 文档「GlobalFlags」「GlobalSize」：在接收者 DragFinish 后问源句柄是否仍有效。
    // 没收到时也记等待结束时的值。每题的源进程到这里退出，不再释放可能已经移交的句柄。
    r->alive = GlobalFlags(h) != GMEM_INVALID_HANDLE && GlobalSize(h) != 0;
    InterlockedExchange(&r->done, 1);
    return 0;
}

static BOOL spawn(PROCESS_INFORMATION *p, const WCHAR *map, const WCHAR *role) {
    WCHAR path[1024], cmd[1200];
    STARTUPINFOW si = {.cb=sizeof(si)};
    DWORD n = GetModuleFileNameW(NULL, path, 1024);
    if (!n || n >= 1024) return FALSE;
    swprintf(cmd, 1200, L"\"%ls\" %ls %ls", path, role, map);
    if (!CreateProcessW(path, cmd, NULL, NULL, FALSE, 0, NULL, NULL, &si, p)) return FALSE;
    CloseHandle(p->hThread);
    return TRUE;
}

// 文档「WaitForSingleObject」「TerminateProcess」。SendMessage 本身可能不返回，只停这一题自己启动的进程。
static DWORD finish(PROCESS_INFORMATION *p, DWORD ms) {
    DWORD code = ~0u;
    if (!p->hProcess) return code;
    if (WaitForSingleObject(p->hProcess, ms) == WAIT_OBJECT_0) GetExitCodeProcess(p->hProcess, &code);
    else if (GetProcessId(p->hProcess) == p->dwProcessId) {
        TerminateProcess(p->hProcess, WAIT_TIMEOUT);
        WaitForSingleObject(p->hProcess, 100);
        code = WAIT_TIMEOUT;
    }
    CloseHandle(p->hProcess);
    return code;
}

static void one(int remote, int send, int wide, int shape) {
    WCHAR name[80];
    swprintf(name, 80, L"Local\\PostDrop-%lu-%d%d%d%d", GetCurrentProcessId(), remote, send, wide, shape);
    printf("%s/%s/%s/%s ", remote ? "process" : "local", send ? "send" : "post",
           wide ? "wide" : "ansi", shapes[shape]);
    HANDLE map = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, sizeof(*r), name);
    if (!map || GetLastError() == ERROR_ALREADY_EXISTS ||
        !(r = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, sizeof(*r)))) {
        if (map) CloseHandle(map);
        puts("map failed");
        return;
    }
    r->remote = remote;
    r->send = send;
    r->wide = wide;
    r->shape = shape;
    r->returned = r->alive = -1;
    PROCESS_INFORMATION src = {0}, dst = {0};
    if (!remote || spawn(&dst, name, L"receive")) spawn(&src, name, L"send");
    DWORD from = finish(&src, 1800);
    InterlockedExchange(&r->done, 1);
    DWORD to = remote ? finish(&dst, 250) : 0;
    printf("ret=%ld wm=%ld files=%u match=%d finish=%ld alive=%ld exit=%08lx/%08lx\n",
           r->returned, r->received, r->count, r->match, r->finished, r->alive, from, to);
    UnmapViewOfFile(r);
    CloseHandle(map);
}

int main(int argc, char **argv) {
    SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX);
    if (argc == 3) {
        HANDLE map = OpenFileMappingA(FILE_MAP_ALL_ACCESS, FALSE, argv[2]);
        if (!map || !(r = MapViewOfFile(map, FILE_MAP_ALL_ACCESS, 0, 0, sizeof(*r)))) return 1;
        return worker(!strcmp(argv[1], "receive"));
    }
    setbuf(stdout, NULL);
    for (int remote = 0; remote < 2; ++remote)
        for (int send = 0; send < 2; ++send)
            for (int wide = 0; wide < 2; ++wide)
                for (int shape = NORMAL; shape <= ONE_ZERO; ++shape)
                    one(remote, send, wide, shape);
    puts("END");
    return 0;
}
