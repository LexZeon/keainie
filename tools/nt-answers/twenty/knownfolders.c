/* knownfolders.c：系统登记的文件夹，每一个问一遍：不带「建」的标志问得到路径吗，路径在盘上吗；再看 C:\Windows 底下平常就有的那些在不在、能不能往里写。
 * 程序拿到路径就用，不会先看在不在。用户名换成 <U>。
 * 编：x86_64-w64-mingw32-gcc -O1 -o knownfolders.exe knownfolders.c -lole32 -lshell32 -luuid */
#define COBJMACROS
#include <windows.h>
#include <shlobj.h>
#include <stdio.h>

static WCHAR user[MAX_PATH];
static const char *shown(const WCHAR *p)
{
    static char b[2 * MAX_PATH]; WCHAR w[2 * MAX_PATH]; int n = lstrlenW(user);
    if (n && !_wcsnicmp(p, user, n)) { lstrcpyW(w, L"<U>"); lstrcatW(w, p + n); } else lstrcpynW(w, p, 2 * MAX_PATH);
    WideCharToMultiByte(CP_UTF8, 0, w, -1, b, sizeof b, 0, 0); return b;
}
struct one { char name[80], line[900]; };
static int cmp(const void *a, const void *b) { return strcmp(((const struct one *)a)->name, ((const struct one *)b)->name); }

int main(void)
{
    IKnownFolderManager *m = NULL; KNOWNFOLDERID *ids = NULL; UINT n = 0, i; HRESULT hr; static struct one all[400];
    static const WCHAR *w[] = { L"Temp", L"Tasks", L"Help", L"INF", L"Media", L"Cursors", L"System", L"Web", L"Logs", L"Installer", L"Prefetch", L"Fonts", L"Globalization", L"Resources", L"assembly", L"Downloaded Program Files", L"debug", L"security", L"AppPatch", L"L2Schemas", L"PolicyDefinitions", L"Registration", L"SoftwareDistribution", L"Performance", L"System32\\drivers\\etc", L"System32\\config", L"System32\\spool\\drivers\\color", L"System32\\Tasks", L"System32\\wbem", L"win.ini", L"system.ini", L"explorer.exe", L"notepad.exe", L"regedit.exe", L"hh.exe", L"write.exe", L"winhlp32.exe" };
    CoInitialize(NULL); SHGetFolderPathW(NULL, CSIDL_PROFILE, NULL, 0, user);
    hr = CoCreateInstance(&CLSID_KnownFolderManager, NULL, CLSCTX_INPROC_SERVER, &IID_IKnownFolderManager, (void **)&m); if (hr) { printf("manager %08lx\n", hr); return 1; }
    hr = IKnownFolderManager_GetFolderIds(m, &ids, &n); printf("ids %08lx\n", hr);
    for (i = 0; i < n && i < 400; i++)
    {
        IKnownFolder *f = NULL; KNOWNFOLDER_DEFINITION d; WCHAR *p = NULL; DWORD at; all[i].name[0] = 0; memset(&d, 0, sizeof d);
        if (!IKnownFolderManager_GetFolder(m, &ids[i], &f) && !IKnownFolder_GetFolderDefinition(f, &d)) WideCharToMultiByte(CP_UTF8, 0, d.pszName, -1, all[i].name, 80, 0, 0);
        hr = SHGetKnownFolderPath(&ids[i], 0, NULL, &p); at = p ? GetFileAttributesW(p) : ~0u;
        sprintf(all[i].line, "%s: kind %d, %08lx %s%s", all[i].name, d.category, hr, p ? shown(p) : "-", !p ? "" : at == ~0u ? " missing" : " there");
    }
    qsort(all, min(n, 400), sizeof *all, cmp); for (i = 0; i < n && i < 400; i++) printf("%s\n", all[i].line);
    for (i = 0; i < sizeof w / sizeof *w; i++) { WCHAR p[MAX_PATH]; DWORD at; GetWindowsDirectoryW(p, MAX_PATH); lstrcatW(p, L"\\"); lstrcatW(p, w[i]); at = GetFileAttributesW(p); printf("windows %ls: %s\n", w[i], at == ~0u ? "missing" : at & 16 ? "folder" : "file"); }
    { WCHAR p[MAX_PATH]; HANDLE h; GetWindowsDirectoryW(p, MAX_PATH); lstrcatW(p, L"\\Temp\\knf.tmp"); h = CreateFileW(p, GENERIC_WRITE, 0, 0, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, 0); printf("write to windows temp %d\n", h != INVALID_HANDLE_VALUE); CloseHandle(h); }
    return 0;
}
