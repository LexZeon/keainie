// SPDX-License-Identifier: MIT
/* 接真机 edit/breakclass 和 breakansi。按微软 EM_SETWORDBREAKPROC、EM_GETHANDLE、
 * EM_SETHANDLE、CallWindowProc 和 SetWindowLongPtr，问换过程前后哪种字交给程序。
 * 只把登记的那一版转给同版的编辑框过程。库 -luser32。 */
#include <windows.h>
#include <stdio.h>
#include <string.h>

static WNDPROC edit_proc, before;
static int reg_w, seen;

static LRESULT CALLBACK outer(HWND h, UINT m, WPARAM w, LPARAM l)
{
    return (reg_w ? CallWindowProcW : CallWindowProcA)(edit_proc, h, m, w, l);
}

/* 用另一版装，按同一版把换回来的句柄交还系统转换。 */
static LRESULT CALLBACK layer(HWND h, UINT m, WPARAM w, LPARAM l)
{
    return (reg_w ? CallWindowProcA : CallWindowProcW)(before, h, m, w, l);
}

static int CALLBACK words(char *text, int at, int n, int action)
{
    if (action == WB_ISDELIMITER && !seen && n >= 4) {
        const unsigned char *s = (const unsigned char *)text;
        printf(" word=%d/%d/%02x%02x%02x%02x", at, n, s[0], s[1], s[2], s[3]);
        seen = 1;
    }
    return 0;
}

static int ask(HWND e, int sub, int send_w)
{
    LRESULT (WINAPI *send)(HWND, UINT, WPARAM, LPARAM) = send_w ? SendMessageW : SendMessageA;
    if (sub) {
        before = (WNDPROC)(reg_w ? SetWindowLongPtrA : SetWindowLongPtrW)(e, GWLP_WNDPROC, (LONG_PTR)layer);
        if (!before) return 1;
    }
    printf(" unicode=%d", IsWindowUnicode(e));
    seen = 0;
    send(e, EM_SETWORDBREAKPROC, 0, (LPARAM)words);
    if (!SetWindowTextW(e, L"abcx\x00e9 def ghi jkl mno pqr")) return 1;
    if (!seen) printf(" word=-");
    HLOCAL old = (HLOCAL)send(e, EM_GETHANDLE, 0, 0);
    if (!old || LocalSize(old) < 10) return 1;
    const unsigned char *s = LocalLock(old);
    if (!s) return 1;
    printf(" get=");
    for (int i = 0; i < 10; ++i) printf("%02x", s[i]);
    LocalUnlock(old);

    /* 两种读法都有结尾的零。与原卷相同，窄串读到 h，宽串读到 hi x。 */
    HLOCAL next = LocalAlloc(LMEM_MOVEABLE | LMEM_ZEROINIT, 64);
    if (!next) return 1;
    void *p = LocalLock(next);
    if (!p) { LocalFree(next); return 1; }
    memcpy(p, L"hi x", sizeof(L"hi x"));
    LocalUnlock(next);
    send(e, EM_SETHANDLE, (WPARAM)next, 0);
    WCHAR text[64] = {0};
    int n = GetWindowTextW(e, text, 64);
    printf(" set=%d", n);
    send(e, EM_SETSEL, 0, 1);
    if (send_w) SendMessageW(e, EM_REPLACESEL, TRUE, (LPARAM)L"AB");
    else SendMessageA(e, EM_REPLACESEL, TRUE, (LPARAM)"AB");
    n = GetWindowTextW(e, text, 64);
    printf(" edit=%d/", n);
    for (int i = 0; i < n; ++i) printf("%04x", text[i]);
    puts("");
    LocalFree(old);
    return 0;
}

static int run(HWND parent, int version)
{
    HINSTANCE instance = GetModuleHandleW(NULL);
    for (reg_w = 0; reg_w <= 1; ++reg_w) {
        if (reg_w) {
            WNDCLASSW c;
            if (!GetClassInfoW(NULL, L"EDIT", &c)) return 1;
            edit_proc = c.lpfnWndProc;
            c.lpfnWndProc = outer;
            c.hInstance = instance;
            c.lpszClassName = L"BufferClass";
            if (!RegisterClassW(&c)) return 1;
        } else {
            WNDCLASSA c;
            if (!GetClassInfoA(NULL, "EDIT", &c)) return 1;
            edit_proc = c.lpfnWndProc;
            c.lpfnWndProc = outer;
            c.hInstance = instance;
            c.lpszClassName = "BufferClass";
            if (!RegisterClassA(&c)) return 1;
        }
        for (int make = 0; make <= 1; ++make)
        for (int sub = 0; sub <= 1; ++sub)
        for (int send = 0; send <= 1; ++send) {
            DWORD style = WS_CHILD | ES_MULTILINE | ES_AUTOVSCROLL;
            printf("Buffer/v%d_%c%c_%d%c", version, "AW"[reg_w], "AW"[make], sub, "AW"[send]);
            HWND e = make ? CreateWindowW(L"BufferClass", L"", style, 0, 0, 40, 240, parent, NULL, instance, NULL)
                          : CreateWindowA("BufferClass", "", style, 0, 0, 40, 240, parent, NULL, instance, NULL);
            if (!e) { puts(" none"); continue; }
            int failed = ask(e, sub, send);
            if (!DestroyWindow(e) || failed) return 1;
        }
        if (!UnregisterClassW(L"BufferClass", instance)) return 1;
    }
    return 0;
}

static int six(void)
{
    static const char xml[] =
        "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">"
        "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" "
        "version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/>"
        "</dependentAssembly></dependency></assembly>";
    WCHAR dir[MAX_PATH], path[MAX_PATH];
    ACTCTXW ctx = { .cbSize = sizeof(ctx), .lpSource = path };
    ULONG_PTR cookie;
    DWORD len = GetTempPathW(MAX_PATH, dir);
    if (!len || len >= MAX_PATH || !GetTempFileNameW(dir, L"ebc", 0, path)) return 0;
    FILE *file = _wfopen(path, L"wb");
    if (!file) { DeleteFileW(path); return 0; }
    fputs(xml, file);
    fclose(file);
    HANDLE handle = CreateActCtxW(&ctx);
    DeleteFileW(path);
    if (handle == INVALID_HANDLE_VALUE) return 0;
    BOOL ok = ActivateActCtx(handle, &cookie);
    ReleaseActCtx(handle);
    return ok && LoadLibraryW(L"comctl32.dll") != NULL;
}

int main(void)
{
    setvbuf(stdout, NULL, _IONBF, 0);
    printf("ACP %u\n", GetACP());
    HWND parent = CreateWindowW(L"STATIC", L"", WS_POPUP, 0, 0, 400, 300, NULL, NULL, NULL, NULL);
    if (!parent || run(parent, 5) || !six() || run(parent, 6)) return 1;
    return !DestroyWindow(parent);
}
