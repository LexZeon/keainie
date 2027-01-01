/* 文档「Common Item Dialog」「Open and Save As Dialog Boxes」：文件名框里打的路径用 / 当分隔时，按「保存」「打开」是什么结果。
 * 另一个线程等框出来，替人按一下确定；两秒还没关就记下还开着几扇框，再取消。 */
#define COBJMACROS
#include <windows.h>
#include <commdlg.h>
#include <shobjidl.h>
#include <stdio.h>
#include <string.h>

static DWORD main_thread;
static int left_open, plain_options;

static BOOL CALLBACK count(HWND w, LPARAM p) {
    WCHAR name[40];
    GetClassNameW(w, name, 40);
    if (IsWindowVisible(w) && !lstrcmpW(name, L"#32770")) { HWND *at = (HWND *)p; for (int i = 0; i < 4; i++) if (!at[i]) { at[i] = w; break; } }
    return TRUE;
}

static int boxes(HWND *at) {
    int n = 0;
    memset(at, 0, 4 * sizeof *at);
    EnumThreadWindows(main_thread, count, (LPARAM)at);
    while (n < 4 && at[n]) n++;
    return n;
}

static DWORD WINAPI press(void *p) {
    const WCHAR *text = p;
    HWND at[4];
    for (int i = 0; i < 50 && !boxes(at); i++) Sleep(100);
    Sleep(600);
    if (!boxes(at)) return 0;
    HWND edit = GetDlgItem(at[0], 0x480); /* edt1，老样子的框 */
    if (text && edit) SetWindowTextW(edit, text);
    if (text && !edit && (edit = GetDlgItem(at[0], 0x47c))) SetWindowTextW(edit, text); /* cmb13 */
    PostMessageW(at[0], WM_COMMAND, IDOK, 0);
    for (int i = 0; i < 20; i++) { Sleep(100); if (!boxes(at)) return 0; }
    left_open = boxes(at);
    for (int i = 0; i < 6 && boxes(at); i++) { int n = boxes(at); while (n--) PostMessageW(at[n], WM_COMMAND, IDCANCEL, 0); Sleep(300); }
    return 0;
}

static void result(const char *how, const WCHAR *name, WCHAR *got) {
    if (got) CharLowerW(got); /* 夹子名的大小写各台机器不一样 */
    printf("%s %ls\t", how, name);
    if (left_open) printf("没关，开着 %d 扇", left_open);
    else if (got) printf("得 %ls", got);
    else printf("关了，没有结果");
    printf("\n"); fflush(stdout);
}

static void fresh(const CLSID *id, const char *how, const WCHAR *name) {
    IFileDialog *d;
    IShellItem *item = NULL, *folder = NULL;
    WCHAR *got = NULL;
    if (CoCreateInstance(id, NULL, CLSCTX_INPROC_SERVER, &IID_IFileDialog, (void **)&d)) return;
    SHCreateItemFromParsingName(L"C:\\Windows\\Temp", NULL, &IID_IShellItem, (void **)&folder);
    if (!plain_options) {
        IFileDialog_SetFolder(d, folder);
        IFileDialog_SetOptions(d, FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR);
    }
    IFileDialog_SetFileName(d, name);
    left_open = 0;
    HANDLE t = CreateThread(NULL, 0, press, NULL, 0, NULL);
    if (!IFileDialog_Show(d, NULL) && !IFileDialog_GetResult(d, &item)) IShellItem_GetDisplayName(item, SIGDN_FILESYSPATH, &got);
    WaitForSingleObject(t, 8000);
    result(how, name, got);
    IFileDialog_Release(d);
}

static UINT_PTR CALLBACK hook(HWND w, UINT m, WPARAM a, LPARAM b) { return 0; }

static void old(BOOL save, BOOL plain, const char *how, const WCHAR *name) {
    WCHAR file[MAX_PATH];
    OPENFILENAMEW o = {sizeof o};
    lstrcpyW(file, name);
    o.lpstrFile = file; o.nMaxFile = MAX_PATH; o.lpstrInitialDir = L"C:\\Windows\\Temp";
    o.Flags = OFN_NOCHANGEDIR | (plain ? 0 : OFN_EXPLORER); o.lpfnHook = hook;
    if (!plain) o.Flags |= OFN_ENABLEHOOK;
    file[0] = 0;
    left_open = 0;
    HANDLE t = CreateThread(NULL, 0, press, (void *)name, 0, NULL);
    BOOL ok = save ? GetSaveFileNameW(&o) : GetOpenFileNameW(&o);
    WaitForSingleObject(t, 8000);
    result(how, name, ok ? file : NULL);
}

int main(int argc, char **argv) {
    static const WCHAR *const saves[] = {L"c:/windows/temp/a1.txt", L"c:\\windows/temp\\a2.txt", L"c:/windows\\temp/a3", L"/windows/temp/a4.txt",
        L"c:/windows/temp", L"c:/windows/temp/", L"c:\\windows\\", L"../a5.txt", L"./a6.txt", L"\"c:/windows/temp/a7.txt\"", L"c:/none/a8.txt", L"a9.txt"};
    static const WCHAR *const opens[] = {L"c:/windows/win.ini", L"/windows/win.ini", L"../win.ini", L"c:/windows", L"\"c:/windows/win.ini\"", L"c:/none/x.txt", L"c:\\windows\\win.ini"};
    const char *what = argc > 1 ? argv[1] : "save";
    main_thread = GetCurrentThreadId();
    CoInitializeEx(NULL, COINIT_APARTMENTTHREADED);
    for (int i = 0; i < (int)ARRAYSIZE(saves); i++) {
        if (!strcmp(what, "save")) fresh(&CLSID_FileSaveDialog, "新存", saves[i]);
        if (!strcmp(what, "plainsave") && i != 11) { plain_options = 1; fresh(&CLSID_FileSaveDialog, "缺省存", saves[i]); }
        if (!strcmp(what, "oldsave")) old(TRUE, FALSE, "老存", saves[i]);
    }
    for (int i = 0; i < (int)ARRAYSIZE(opens); i++) {
        if (!strcmp(what, "open")) fresh(&CLSID_FileOpenDialog, "新开", opens[i]);
        if (!strcmp(what, "plainopen")) { plain_options = 1; fresh(&CLSID_FileOpenDialog, "缺省开", opens[i]); }
        if (!strcmp(what, "oldopen")) old(FALSE, FALSE, "老开", opens[i]);
    }
    fflush(stdout);
    TerminateProcess(GetCurrentProcess(), 0);
    return 0;
}
