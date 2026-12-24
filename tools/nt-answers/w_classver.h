/* SPDX-License-Identifier: MIT
 * 带版本的窗口类（v5-94；文档「Enabling Visual Styles」「GetClassName」「RealGetWindowClass」「FindWindowExW」「GetClassLongPtr」GCW_ATOM）：
 * 清单里写了公共控件第 6 版的程序，它的按钮、列表和没写的程序的同名、不同类。写一份点名第 6 版的清单开激活上下文，
 * 上下文里外各建几个，问名字、原子、过程、互相找不找得到。
 * window.c 在 main 前包含这个文件，调 probe_class_version()。 */
#include <commctrl.h>

typedef UINT (WINAPI *CV_REAL)(HWND, LPWSTR, UINT);

static void cv_window(const char *tag, HWND w, CV_REAL real)
{
    WCHAR name[80] = L"?", real_name[80] = L"?", small[4] = L"??";
    int n = GetClassNameW(w, name, 80), r = (int)real(w, real_name, 80), s = GetClassNameW(w, small, 4);
    printf("Window/cv_name_%s\tname=%ls len=%d real=%ls len=%d small=%ls len=%d atom=%d\n", tag, name, n, real_name, r, small, s,
           GetClassLongPtrW(w, GCW_ATOM) >= 0xC000);
}

static void probe_class_version(void)
{
    static const WCHAR *const classes[3] = {L"Button", L"SysTreeView32", L"SysListView32"};
    static const char *const tags[3] = {"button", "tree", "list"};
    HINSTANCE me = GetModuleHandleW(NULL);
    CV_REAL real = (CV_REAL)(void *)GetProcAddress(GetModuleHandleW(L"user32.dll"), "RealGetWindowClassW");
    WCHAR path[MAX_PATH];
    ACTCTXW ctx;
    HANDLE h;
    ULONG_PTR cookie = 0;
    HWND top, plain, with, w, seen[8];
    WNDCLASSEXW a, b;
    int i, n;
    {
        static const char manifest[] =
            "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n"
            "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\">"
            "<assemblyIdentity type=\"win32\" name=\"keainie.answers\" version=\"1.0.0.0\" processorArchitecture=\"*\"/>"
            "<dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\""
            " processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency></assembly>";
        DWORD wrote = 0;
        HANDLE f;
        GetTempPathW(MAX_PATH - 20, path);
        lstrcatW(path, L"keainie-cv.manifest");
        f = CreateFileW(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_ATTRIBUTE_NORMAL, NULL);
        if (f != INVALID_HANDLE_VALUE) { WriteFile(f, manifest, sizeof manifest - 1, &wrote, NULL); CloseHandle(f); }
    }
    memset(&ctx, 0, sizeof ctx);
    ctx.cbSize = sizeof ctx;
    ctx.lpSource = path;
    h = CreateActCtxW(&ctx);
    DeleteFileW(path);
    printf("Window/cv_context\tmade=%d real=%d\n", h != INVALID_HANDLE_VALUE, real != NULL);
    if (h == INVALID_HANDLE_VALUE || !real) return;
    LoadLibraryW(L"comctl32.dll");
    InitCommonControls();
    top = CreateWindowExW(0, L"Static", L"cv", WS_POPUP, 0, 0, 200, 200, NULL, NULL, me, NULL);
    for (i = 0; i < 3; i++) {
        plain = CreateWindowExW(0, classes[i], L"plain", WS_CHILD, 0, 0, 50, 20, top, (HMENU)1, me, NULL);
        ActivateActCtx(h, &cookie);
        LoadLibraryW(L"comctl32.dll");
        with = CreateWindowExW(0, classes[i], L"with", WS_CHILD, 0, 30, 50, 20, top, (HMENU)2, me, NULL);
        DeactivateActCtx(0, cookie);
        printf("Window/cv_made_%s\tplain=%d with=%d\n", tags[i], plain != NULL, with != NULL);
        if (!plain || !with) continue;
        cv_window(tags[i], plain, real);
        {
            char tag[32];
            snprintf(tag, sizeof tag, "%s_with", tags[i]);
            cv_window(tag, with, real);
        }
        printf("Window/cv_atom_%s\tsame_atom=%d same_proc=%d\n", tags[i], GetClassLongPtrW(plain, GCW_ATOM) == GetClassLongPtrW(with, GCW_ATOM),
               GetClassLongPtrW(plain, GCLP_WNDPROC) == GetClassLongPtrW(with, GCLP_WNDPROC));
        /* 照名字找：上下文外、上下文里，拿对方的原子找 */
        for (n = 0, w = NULL; n < 8 && (w = FindWindowExW(top, w, classes[i], NULL)); n++) seen[n] = w;
        printf("Window/cv_find_%s\toutside n=%d first=%s", tags[i], n, !n ? "-" : seen[0] == plain ? "plain" : "with");
        ActivateActCtx(h, &cookie);
        for (n = 0, w = NULL; n < 8 && (w = FindWindowExW(top, w, classes[i], NULL)); n++) seen[n] = w;
        printf(" inside n=%d first=%s", n, !n ? "-" : seen[0] == plain ? "plain" : "with");
        DeactivateActCtx(0, cookie);
        for (n = 0, w = NULL; n < 8 && (w = FindWindowExW(top, w, (LPCWSTR)MAKEINTATOM(GetClassLongPtrW(with, GCW_ATOM)), NULL)); n++) seen[n] = w;
        printf(" atom n=%d\n", n);
        /* 查类：上下文外、里 */
        memset(&a, 0, sizeof a); memset(&b, 0, sizeof b);
        a.cbSize = b.cbSize = sizeof a;
        n = GetClassInfoExW(NULL, classes[i], &a) != 0;
        ActivateActCtx(h, &cookie);
        n |= (GetClassInfoExW(NULL, classes[i], &b) != 0) << 1;
        DeactivateActCtx(0, cookie);
        printf("Window/cv_info_%s\tok=%d plain=%d with=%d\n", tags[i], n, (LONG_PTR)a.lpfnWndProc == (LONG_PTR)GetClassLongPtrW(plain, GCLP_WNDPROC),
               (LONG_PTR)b.lpfnWndProc == (LONG_PTR)GetClassLongPtrW(with, GCLP_WNDPROC));
        DestroyWindow(plain);
        DestroyWindow(with);
    }
    DestroyWindow(top);
    ReleaseActCtx(h);
}
