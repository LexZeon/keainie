// SPDX-License-Identifier: MIT
/* 打开、另存框刚弹出来时，焦点在哪、文件名选中了哪一段：直接打字应当换掉哪些。
   IFileSaveDialog、IFileOpenDialog、GetSaveFileName、GetOpenFileName × 几种默认名。另一条线程等框出来，问完就取消。
   -lole32 -luuid -lcomdlg32 -luser32 */
#define _WIN32_WINNT 0x0A00
#define COBJMACROS
#include <windows.h>
#include <commdlg.h>
#include <shobjidl.h>
#include <stdio.h>
static DWORD ui; static volatile HWND found;
static BOOL CALLBACK each(HWND w, LPARAM l) { char c[64]; (void)l; GetClassNameA(w, c, 64); if (IsWindowVisible(w) && !lstrcmpA(c, "#32770")) { found = w; return FALSE; } return TRUE; }
static DWORD WINAPI watcher(void *a) {
    char c[64]; WCHAR t[260]; GUITHREADINFO i = { sizeof i }; DWORD s = 9999, e = 9999; HWND f = 0; (void)a; found = 0;
    for (int n = 0; n < 200 && !found; n++) { EnumThreadWindows(ui, each, 0); Sleep(50); }
    if (!found) { puts("  no dialog"); return 0; }
    for (int n = 0; n < 100; n++) { GetGUIThreadInfo(ui, &i); f = i.hwndFocus; GetClassNameA(f, c, 64); if (f && !lstrcmpA(c, "Edit")) break; Sleep(50); }
    Sleep(500); GetGUIThreadInfo(ui, &i); f = i.hwndFocus; GetClassNameA(f, c, 64); SendMessageW(f, WM_GETTEXT, 260, (LPARAM)t); SendMessageW(f, EM_GETSEL, (WPARAM)&s, (LPARAM)&e);
    printf("  focus %s, %s, %s selected\n", c, *t ? "has the name" : "empty", !*t ? "nothing to be" : s == 0 && e == (DWORD)lstrlenW(t) ? "all" : s == e ? "nothing" : "part"); /* 扩展名显不显示跟着「隐藏已知扩展名」走，不比 */
    /* 直接打一个字 */
    SendMessageW(f, WM_CHAR, 'Q', 1); SendMessageW(f, WM_GETTEXT, 260, (LPARAM)t); printf("  after typing \"%ls\"\n", t); fflush(stdout);
    PostMessageW(found, WM_COMMAND, IDCANCEL, 0); return 0; }
static HANDLE watch(const char *what, const WCHAR *name) { printf("%s \"%ls\"\n", what, name); fflush(stdout); return CreateThread(0, 0, watcher, 0, 0, 0); }
int main(void) {
    static const WCHAR *names[] = { L"", L"hello", L"hello.txt", L"two dots.tar.gz", L".hidden", L"C:\\Windows\\win.ini" }; static const COMDLG_FILTERSPEC types[] = { { L"Text", L"*.txt" }, { L"All", L"*.*" } };
    ui = GetCurrentThreadId(); CoInitialize(0);
    for (int k = 0; k < 4; k++) for (int n = 0; n < 6; n++) {
        if (k < 2) { IFileDialog *d; HRESULT r = CoCreateInstance(k ? &CLSID_FileOpenDialog : &CLSID_FileSaveDialog, 0, CLSCTX_INPROC_SERVER, &IID_IFileDialog, (void **)&d); if (r) { printf("no dialog %lx\n", r); continue; }
            IFileDialog_SetFileTypes(d, 2, types); if (n < 5) IFileDialog_SetFileName(d, names[n]); else continue; HANDLE h = watch(k ? "IFileOpenDialog" : "IFileSaveDialog", names[n]); r = IFileDialog_Show(d, 0); WaitForSingleObject(h, 20000); printf("  shows %lx\n", r); IFileDialog_Release(d); }
        else { WCHAR f[260]; lstrcpyW(f, names[n]); OPENFILENAMEW o = { sizeof o }; o.lpstrFile = f; o.nMaxFile = 260; o.lpstrFilter = L"Text\0*.txt\0All\0*.*\0"; o.Flags = OFN_EXPLORER; HANDLE h = watch(k == 2 ? "GetSaveFileName" : "GetOpenFileName", names[n]);
            BOOL r = k == 2 ? GetSaveFileNameW(&o) : GetOpenFileNameW(&o); WaitForSingleObject(h, 20000); printf("  answers %d %lx\n", r, CommDlgExtendedError()); } }
    puts("end"); return 0; }
