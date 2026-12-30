// SPDX-License-Identifier: MIT
/* 程序少了 dll、dll 坏了、dll 没能启动时弹什么框，几个，谁能让它不弹；出错模式怎么传给子进程。
   题把自己抄成要的样子：改导入表里的名字，改成 dll。不印微软的句子，只印提到了哪些名字。
   x86_64-w64-mingw32-gcc -O1 dllerror.c -lversion -lwinmm -luser32 */
#include <windows.h>
#include <mmsystem.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* 导出名和 GetFileVersionInfoSizeA 一样长，抄成 dll 以后给另一份抄件导入 */
__declspec(dllexport) DWORD KeainieStandInFunctionA(const char *a, DWORD *b) { return 0; }
__declspec(dllexport) BOOL WINAPI enter_well(HINSTANCE h, DWORD why, void *p) { return TRUE; }
__declspec(dllexport) BOOL WINAPI enter_badly(HINSTANCE h, DWORD why, void *p) { return FALSE; }

static char dir[MAX_PATH], *image;
static long size;

static void swap(char *b, const char *from, const char *to) {
    size_t n = strlen(from);
    for (long i = 0; i + (long)n < size; i++)
        if (!_strnicmp(b + i, from, n) && !b[i + n]) memcpy(b + i, to, n);
}

/* version、winmm、函数各改成什么；enter 不空时改成 dll；machine 不是 0 时改处理器 */
static void copy(const char *name, const char *version, const char *winmm, const char *function, void *enter, WORD machine) {
    char to[MAX_PATH], *b = malloc(size);
    memcpy(b, image, size);
    if (version) swap(b, "version.dll", version);
    if (winmm) swap(b, "winmm.dll", winmm);
    if (function) swap(b, "GetFileVersionInfoSizeA", function);
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(b + ((IMAGE_DOS_HEADER *)b)->e_lfanew);
    if (enter) {
        nt->FileHeader.Characteristics |= IMAGE_FILE_DLL;
        nt->OptionalHeader.AddressOfEntryPoint = (char *)enter - (char *)GetModuleHandleA(0);
        memset(&nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_TLS], 0, sizeof(IMAGE_DATA_DIRECTORY));
    }
    if (machine) nt->FileHeader.Machine = machine;
    snprintf(to, MAX_PATH, "%s\\%s", dir, name);
    FILE *f = fopen(to, "wb");
    fwrite(b, 1, size, f);
    fclose(f);
    free(b);
}

static void drop(const char *name) {
    char at[MAX_PATH];
    snprintf(at, MAX_PATH, "%s\\%s", dir, name);
    DeleteFileA(at);
}

static const char *names[] = {"nosuch1.dll", "nosu2.dll", "dllemid.dll", "dllerror-t.exe", "GetFileVersionInfoSizeQ",
                              "0xc000007b", "0xc000012f", "0xc0000142"};
static char texts[2000];
static int shown;
static DWORD child;
static HWND before, box;
static const char *now;

static BOOL CALLBACK kid(HWND w, LPARAM l) {
    char c[64], t[600] = "";
    GetClassNameA(w, c, 64);
    SendMessageTimeoutA(w, WM_GETTEXT, 600, (LPARAM)t, SMTO_ABORTIFHUNG, 1000, 0);
    if (!strcmp(c, "Button")) printf("    button %s id %ld\n", t, GetWindowLongA(w, GWL_ID));
    else strncat(texts, t, sizeof(texts) - strlen(texts) - 1);
    return 1;
}
static BOOL CALLBACK top(HWND w, LPARAM l) {
    char c[64], t[300] = "";
    GetWindowTextA(w, t, 300);
    if (!IsWindowVisible(w) || !strstr(t, "dllerror-t")) return 1;
    GetClassNameA(w, c, 64);
    if (strcmp(c, "#32770")) return 1;
    box = w;
    if (w == before) return 1;
    before = w;
    DWORD pid = 0;
    GetWindowThreadProcessId(w, &pid);
    texts[0] = 0;
    shown++;
    printf("  window %s | %s\n", c, t);
    printf("    owner %d topmost %d enabled %d\n", GetWindow(w, GW_OWNER) != 0,
           (GetWindowLongA(w, GWL_EXSTYLE) & WS_EX_TOPMOST) != 0, IsWindowEnabled(w));
    printf("    in the child %d\n", pid == child);
    EnumChildWindows(w, kid, 0);
    CharLowerA(texts);
    int dlls = 0;
    for (int i = 0; i < (int)(sizeof names / sizeof *names); i++) {
        char low[64];
        strcpy(low, names[i]);
        CharLowerA(low);
        if (strstr(texts, low)) printf("    says %s in %s\n", names[i], now), dlls += i < 3;
    }
    /* 比的时候不看行的先后，都带上是哪一回，多说了一个才看得出来 */
    printf("    dlls named in %s: %d\n", now, dlls);
    return 1;
}

static void go(const char *what, const char *args, UINT mode, DWORD flags) {
    char line[MAX_PATH + 300];
    STARTUPINFOA si = {sizeof si};
    PROCESS_INFORMATION pi;
    DWORD w = WAIT_TIMEOUT, x = 0;
    /* 不让它拿着题的输出：真 Windows 不继承也会把标准句柄抄过去 */
    si.dwFlags = STARTF_USESTDHANDLES;
    snprintf(line, sizeof line, "\"%s\\dllerror-t.exe\" %s", dir, args);
    SetErrorMode(mode);
    BOOL ok = CreateProcessA(0, line, 0, 0, 0, flags, 0, dir, &si, &pi);
    printf("%s, mode %x, flags %lx: %d\n", what, mode, flags, ok);
    if (!ok) { printf("  error %lu\n", GetLastError()); return; }
    child = pi.dwProcessId;
    now = what;
    before = 0;
    shown = 0;
    for (int i = 0; i < 50 && w == WAIT_TIMEOUT; i++) {
        w = WaitForSingleObject(pi.hProcess, 100);
        if (w != WAIT_TIMEOUT) break;
        box = 0;
        EnumWindows(top, 0);
        if (box) PostMessageA(box, WM_COMMAND, IDOK, 0), PostMessageA(box, WM_CLOSE, 0, 0);
    }
    if (w == WAIT_TIMEOUT) printf("  stuck\n"), TerminateProcess(pi.hProcess, 0xdead), WaitForSingleObject(pi.hProcess, 2000);
    GetExitCodeProcess(pi.hProcess, &x);
    printf("  windows %d exit %08lx\n", shown, x);
    CloseHandle(pi.hProcess);
    CloseHandle(pi.hThread);
    fflush(stdout);
}

int main(int c, char **v) {
    if (c > 7) { DWORD h; GetFileVersionInfoSizeA("x", &h); timeGetTime(); }
    if (c > 1 && !strcmp(v[1], "x")) return 0x77;
    if (c > 1 && !strcmp(v[1], "mode")) return GetErrorMode();
    if (c > 1 && !strcmp(v[1], "load")) {
        HMODULE m = LoadLibraryA("dllemid.dll");
        return m ? 1 : 0x1000 + GetLastError();
    }
    /* 分四份问真 Windows，一份一分钟以内；a 是全部 */
    int part = c > 1 ? atoi(v[1]) : 0;
    char me[MAX_PATH], to[MAX_PATH];
    setvbuf(stdout, 0, _IONBF, 0);
    GetModuleFileNameA(0, me, MAX_PATH);
    GetTempPathA(MAX_PATH, dir);
    strcat(dir, "dllerror-dir");
    CreateDirectoryA(dir, 0);
    FILE *f = fopen(me, "rb");
    fseek(f, 0, SEEK_END);
    size = ftell(f);
    rewind(f);
    image = malloc(size);
    fread(image, 1, size, f);
    fclose(f);
    IMAGE_NT_HEADERS *nt = (IMAGE_NT_HEADERS *)(image + ((IMAGE_DOS_HEADER *)image)->e_lfanew);
    printf("can move %d\n", nt->OptionalHeader.DataDirectory[IMAGE_DIRECTORY_ENTRY_BASERELOC].Size != 0);

    snprintf(to, MAX_PATH, "%s\\dllemid.dll", dir);
    if (part && part != 1) goto second;
    copy("dllerror-t.exe", 0, 0, 0, 0, 0);
    static const UINT modes[] = {0, 1, 2, 4, 0x8000, 0x8003, 0x10};
    for (int i = 0; i < 7; i++) {
        go("inherit", "mode", modes[i], 0);
        go("inherit", "mode", modes[i], CREATE_DEFAULT_ERROR_MODE);
    }

second:
    if (part && part != 2) goto third;
    copy("dllerror-t.exe", "nosuch1.dll", 0, 0, 0, 0);
    go("one missing", "x", 0, 0);
    go("one missing", "x", 1, 0);
    go("one missing", "x", 1, CREATE_DEFAULT_ERROR_MODE);
    go("one missing", "x", 2, 0);
    go("one missing", "x", 0x8000, 0);
    go("one missing", "x", 0, CREATE_NO_WINDOW);
    go("one missing", "x", 0, DETACHED_PROCESS);

    copy("dllerror-t.exe", "nosuch1.dll", "nosu2.dll", 0, 0, 0);
    go("two missing", "x", 0, 0);

third:
    if (part && part != 3) goto fourth;
    copy("dllerror-t.exe", "dllemid.dll", 0, "KeainieStandInFunctionA", 0, 0);
    copy("dllemid.dll", "nosuch1.dll", 0, 0, enter_well, 0);
    go("missing behind another", "x", 0, 0);
    copy("dllemid.dll", 0, 0, 0, enter_well, 0);
    go("all there", "x", 0, 0);
    copy("dllemid.dll", 0, 0, 0, enter_badly, 0);
    go("entry says no", "x", 0, 0);
    go("entry says no", "x", 1, 0);
    copy("dllemid.dll", 0, 0, 0, enter_well, nt->FileHeader.Machine == IMAGE_FILE_MACHINE_I386 ? IMAGE_FILE_MACHINE_AMD64 : IMAGE_FILE_MACHINE_I386);
    go("another processor", "x", 0, 0);
    f = fopen(to, "wb");
    for (int i = 0; i < 600; i++) fputc('k', f);
    fclose(f);
    go("not a dll", "x", 0, 0);
    go("not a dll", "x", 1, 0);
    f = fopen(to, "wb");
    fclose(f);
    go("empty file", "x", 0, 0);
    drop("dllemid.dll");

    copy("dllerror-t.exe", 0, 0, "GetFileVersionInfoSizeQ", 0, 0);
    go("function missing", "x", 0, 0);

fourth:
    if (part && part != 4) goto done;
    copy("dllerror-t.exe", 0, 0, 0, 0, 0);
    go("load, no file", "load", 0, 0);
    copy("dllemid.dll", "nosuch1.dll", 0, 0, enter_well, 0);
    go("load, missing behind", "load", 0, 0);
    copy("dllemid.dll", 0, 0, 0, enter_badly, 0);
    go("load, entry says no", "load", 0, 0);
    f = fopen(to, "wb");
    for (int i = 0; i < 600; i++) fputc('k', f);
    fclose(f);
    go("load, not a dll", "load", 0, 0);
    go("load, not a dll", "load", 1, 0);
    f = fopen(to, "wb");
    fclose(f);
    go("load, empty file", "load", 0, 0);
    copy("dllemid.dll", 0, 0, 0, enter_well, nt->FileHeader.Machine == IMAGE_FILE_MACHINE_I386 ? IMAGE_FILE_MACHINE_AMD64 : IMAGE_FILE_MACHINE_I386);
    go("load, another processor", "load", 0, 0);

done:
    drop("dllemid.dll");
    drop("dllerror-t.exe");
    RemoveDirectoryA(dir);
    return 0;
}
