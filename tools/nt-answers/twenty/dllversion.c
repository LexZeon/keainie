/* 文档「DllGetVersion」「DLLVERSIONINFO」：系统的各个 dll 说自己是几版。旧控件库、新控件库（清单里写了 6.0）分开问。 */
#include <windows.h>
#include <shlwapi.h>
#include <stdio.h>
#include <string.h>

typedef HRESULT (CALLBACK *Get)(DLLVERSIONINFO *);

static void ask(const char *name) {
    HMODULE m = LoadLibraryA(name);
    Get get = m ? (Get)(void *)GetProcAddress(m, "DllGetVersion") : NULL;
    DLLVERSIONINFO2 v;
    HRESULT hr;
    printf("%s 装%d 有%d", name, m != NULL, get != NULL);
    if (get) {
        static const DWORD sizes[] = {sizeof(DLLVERSIONINFO), sizeof(DLLVERSIONINFO2), 0, 16, 28};
        for (int i = 0; i < 5; i++) {
            memset(&v, 0xcc, sizeof v); v.info1.cbSize = sizes[i];
            hr = get(&v.info1);
            printf(" | %lu %lx", sizes[i], hr);
            if (!hr) printf(" %lu.%lu 平台%lu", v.info1.dwMajorVersion, v.info1.dwMinorVersion, v.info1.dwPlatformID);
        }
    }
    printf("\n"); fflush(stdout);
}

int main(int argc, char **argv) {
    static const char *const all[] = {"comctl32.dll", "shell32.dll", "shlwapi.dll", "browseui.dll", "shdocvw.dll", "mshtml.dll", "urlmon.dll", "wininet.dll", "comdlg32.dll", "riched20.dll", "msftedit.dll", "explorerframe.dll", "ieframe.dll", "inetcomm.dll", "msi.dll", "cryptui.dll", "shdoclc.dll", "dbghelp.dll", "msxml3.dll", "msxml6.dll", "webcheck.dll", "hhctrl.ocx", "mlang.dll", "uxtheme.dll", "ntshrui.dll", "msident.dll", "occache.dll", "actxprxy.dll", "jscript.dll", "vbscript.dll"};
    if (argc > 1 && !strcmp(argv[1], "v6")) {
        ACTCTXA a = {sizeof a}; ULONG_PTR cookie; char path[MAX_PATH]; HANDLE f, h; DWORD n;
        static const char text[] = "<assembly xmlns=\"urn:schemas-microsoft-com:asm.v1\" manifestVersion=\"1.0\"><dependency><dependentAssembly><assemblyIdentity type=\"win32\" name=\"Microsoft.Windows.Common-Controls\" version=\"6.0.0.0\" processorArchitecture=\"*\" publicKeyToken=\"6595b64144ccf1df\" language=\"*\"/></dependentAssembly></dependency></assembly>";
        GetTempPathA(MAX_PATH, path); strcat(path, "dllversion.manifest");
        f = CreateFileA(path, GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, 0, NULL); WriteFile(f, text, sizeof text - 1, &n, NULL); CloseHandle(f);
        a.lpSource = path; h = CreateActCtxA(&a); printf("清单 %d 开 %d\n", h != INVALID_HANDLE_VALUE, ActivateActCtx(h, &cookie));
        ask("comctl32.dll"); DeleteFileA(path);
    } else for (int i = 0; i < (int)ARRAYSIZE(all); i++) ask(all[i]);
    fflush(stdout); TerminateProcess(GetCurrentProcess(), 0); return 0;
}
