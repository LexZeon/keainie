/* SPDX-License-Identifier: MIT
 * 微软 RmStartSession、RmRegisterResources、RmGetList、RM_UNIQUE_PROCESS、RmEndSession。
 * 单进程问登记前后、复用、短表和会话隔离，另传 pair 问子进程独占。只列，不要求关程序。
 * images 和 image-pair 要先用同一位数编好本目录的 rmimage.dll，放在一次性工作目录里。
 * gcc -O1 -Wall -Wextra -Werror -static rmfiles.c -lrstrtmgr -o rmfiles.exe */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <restartmanager.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

static RM_UNIQUE_PROCESS identity(HANDLE process, DWORD pid)
{
    FILETIME exit, kernel, user;
    RM_UNIQUE_PROCESS app = {0};
    if (GetProcessTimes(process, &app.ProcessStartTime, &exit, &kernel, &user))
        app.dwProcessId = pid;
    return app;
}

static void list(DWORD session, const char *name, const RM_UNIQUE_PROCESS *expected)
{
    RM_PROCESS_INFO apps[2];
    UINT need = 99, count = 0;
    DWORD reason = 99, result;
    result = RmGetList(session, &need, &count, NULL, &reason);
    printf("%s short=%lu need=%u count=%u reason=%lu", name, result, need, count, reason);
    memset(apps, 0, sizeof(apps));
    need = reason = 99;
    count = 2;
    result = RmGetList(session, &need, &count, apps, &reason);
    printf(" full=%lu need=%u count=%u reason=%lu", result, need, count, reason);
    if (!result && count)
        printf(" pid=%d start=%d name=%d type=%d status=%lu restart=%d",
               apps[0].Process.dwProcessId == expected->dwProcessId,
               !CompareFileTime(&apps[0].Process.ProcessStartTime, &expected->ProcessStartTime),
               !!apps[0].strAppName[0], (int)apps[0].ApplicationType, apps[0].AppStatus, apps[0].bRestartable);
    puts("");
}

/* 父进程建两个事件，子进程打开，子程序自己退出。文件就在这次新建的目录里。 */
static int hold(DWORD parent, BOOL image)
{
    WCHAR name[80];
    swprintf(name, 80, L"Local\\RmReady%lu", parent);
    HANDLE ready = OpenEventW(EVENT_MODIFY_STATE, FALSE, name);
    swprintf(name, 80, L"Local\\RmDone%lu", parent);
    HANDLE done = OpenEventW(SYNCHRONIZE, FALSE, name);
    if (!ready || !done) return 3;
    WCHAR path[MAX_PATH];
    if (image) {
        DWORD length = GetFullPathNameW(L"held.dll", MAX_PATH, path, NULL);
        if (!length || length >= MAX_PATH) return 3;
    }
    HMODULE module = image ? LoadLibraryW(path) : NULL;
    HANDLE file = image ? NULL : CreateFileW(L"data.txt", GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    if ((image && !module) || file == INVALID_HANDLE_VALUE || !SetEvent(ready)) return 3;
    DWORD result = WaitForSingleObject(done, 15000);
    if (image) FreeLibrary(module);
    else CloseHandle(file);
    CloseHandle(ready);
    CloseHandle(done);
    return result != WAIT_OBJECT_0;
}

static int pair(DWORD session, const WCHAR *dir, BOOL image)
{
    WCHAR self[MAX_PATH], command[MAX_PATH + 48], name[80];
    STARTUPINFOW si = {0};
    PROCESS_INFORMATION pi;
    DWORD pid = GetCurrentProcessId(), code = 1;
    swprintf(name, 80, L"Local\\RmReady%lu", pid);
    HANDLE ready = CreateEventW(NULL, TRUE, FALSE, name);
    if (!ready || GetLastError() == ERROR_ALREADY_EXISTS) return 4;
    swprintf(name, 80, L"Local\\RmDone%lu", pid);
    HANDLE done = CreateEventW(NULL, TRUE, FALSE, name);
    if (!done || GetLastError() == ERROR_ALREADY_EXISTS) return 4;
    DWORD length = GetModuleFileNameW(NULL, self, MAX_PATH);
    if (!length || length >= MAX_PATH ||
        swprintf(command, MAX_PATH + 48, L"\"%ls\" %ls %lu", self, image ? L"load" : L"hold", pid) < 0) return 4;
    si.cb = sizeof(si);
    if (!CreateProcessW(self, command, NULL, NULL, FALSE, 0, NULL, dir, &si, &pi)) return 4;
    RM_UNIQUE_PROCESS child = identity(pi.hProcess, pi.dwProcessId);
    DWORD wait = WaitForSingleObject(ready, 8000);
    if (!wait) list(session, image ? "loaded-child" : "child", &child);
    SetEvent(done);
    if (!WaitForSingleObject(pi.hProcess, 18000)) GetExitCodeProcess(pi.hProcess, &code);
    CloseHandle(pi.hThread);
    CloseHandle(pi.hProcess);
    CloseHandle(ready);
    CloseHandle(done);
    list(session, image ? "unloaded-child" : "gone", &child);
    return wait || code;
}

/* 微软 RmGetList、LoadLibraryW、FreeLibrary、CreateFileMappingW 和真机 deleting.c。
 * 登记原名，经另一个名字装两次。另问只留映像区段、只留视图、普通数据映射。
 * 只查询，不调用 RmShutdown。 */
static int images(const WCHAR *dir, const RM_UNIQUE_PROCESS *me, BOOL child)
{
    WCHAR path[MAX_PATH], alias[MAX_PATH], key[CCH_RM_SESSION_KEY+1];
    DWORD session;
    swprintf(path, MAX_PATH, L"%ls\\original.dll", dir);
    swprintf(alias, MAX_PATH, L"%ls\\held.dll", dir);
    LPCWSTR name = path;
    if (!CopyFileW(L"rmimage.dll", path, TRUE) || !CreateHardLinkW(alias, path, NULL) ||
        RmStartSession(&session, 0, key) || RmRegisterResources(session, 1, &name, 0, NULL, 0, NULL)) return 6;
    list(session, "before", me);
    if (child && pair(session, dir, TRUE)) return 7;
    HMODULE direct = LoadLibraryW(path);
    if (!direct) return 8;
    list(session, "direct", me);
    if (!FreeLibrary(direct)) return 8;
    list(session, "direct-gone", me);
    HMODULE first = LoadLibraryW(alias), second = LoadLibraryW(alias);
    if (!first || !second) return 8;
    list(session, "loaded", me);
    if (!FreeLibrary(first)) return 8;
    list(session, "retained", me);
    HANDLE file = CreateFileW(path, GENERIC_READ, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (file == INVALID_HANDLE_VALUE) return 8;
    list(session, "both", me);
    if (!CloseHandle(file) || !FreeLibrary(second)) return 8;
    list(session, "unloaded", me);
    for (int image = 1; image >= 0; --image) {
        file = CreateFileW(alias, GENERIC_READ | GENERIC_EXECUTE, 7, NULL, OPEN_EXISTING, 0, NULL);
        if (file == INVALID_HANDLE_VALUE) return 9;
        HANDLE map = CreateFileMappingW(file, NULL, PAGE_READONLY | (image ? SEC_IMAGE : 0), 0, 0, NULL);
        if (!CloseHandle(file) || !map) return 9;
        list(session, image ? "image-section" : "data-section", me);
        void *view = MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0);
        if (!view || !CloseHandle(map)) return 9;
        list(session, image ? "image-view" : "data-view", me);
        if (!UnmapViewOfFile(view)) return 9;
        list(session, image ? "image-gone" : "data-gone", me);
    }
    if (RmEndSession(session) || !DeleteFileW(alias) || !DeleteFileW(path) || !RemoveDirectoryW(dir)) return 10;

    /* 据微软 GetModuleFileNameW，再单独登记主程序，不和 DLL 的占用混在一起。 */
    DWORD length = GetModuleFileNameW(NULL, path, MAX_PATH);
    if (!length || length >= MAX_PATH || RmStartSession(&session, 0, key) ||
        RmRegisterResources(session, 1, &name, 0, NULL, 0, NULL)) return 11;
    list(session, "executable", me);
    return RmEndSession(session) != ERROR_SUCCESS;
}

#ifdef KEAINIE_RM_TEST
/* ADR 0390：同一进程的两条线程，一边列，一边结束后立刻复用会话槽。
 * 读者可以拿到旧名单或得知会话已结束，不能成功读到新会话的空名单。 */
struct reading {
    HANDLE begin, entered, done;
    DWORD session;
    RM_UNIQUE_PROCESS me;
    unsigned int old, ended;
};

static DWORD WINAPI reader(void *opaque)
{
    struct reading *r = opaque;
    for (int i = 0; i < 32; ++i) {
        RM_PROCESS_INFO app;
        DWORD reason = 0;
        UINT need = 0, count = 1;
        if (WaitForSingleObject(r->begin, 3000) || !SetEvent(r->entered)) return 1;
        DWORD rc = RmGetList(r->session, &need, &count, &app, &reason);
        if (rc == ERROR_INVALID_HANDLE) ++r->ended;
        else if (!rc && need == 1 && count == 1 && app.Process.dwProcessId == r->me.dwProcessId &&
                 !CompareFileTime(&app.Process.ProcessStartTime, &r->me.ProcessStartTime)) ++r->old;
        else return 2;
        if (!SetEvent(r->done)) return 3;
    }
    return 0;
}

static int reuse(LPCWSTR file, RM_UNIQUE_PROCESS me)
{
    struct reading r = {0};
    WCHAR key[CCH_RM_SESSION_KEY+1];
    DWORD next, code = 1;
    LPCWSTR paths[32];
    for (int i = 0; i < 32; ++i) paths[i] = file;
    r.me = me;
    r.begin = CreateEventW(NULL, FALSE, FALSE, NULL);
    r.entered = CreateEventW(NULL, FALSE, FALSE, NULL);
    r.done = CreateEventW(NULL, FALSE, FALSE, NULL);
    if (!r.begin || !r.entered || !r.done) return 1;
    HANDLE thread = CreateThread(NULL, 0, reader, &r, 0, NULL);
    if (!thread) return 1;
    for (int i = 0; i < 32; ++i) {
        if (RmStartSession(&r.session, 0, key) || RmRegisterResources(r.session, 32, paths, 0, NULL, 0, NULL) ||
            RmRegisterResources(r.session, 0, NULL, 1, &me, 0, NULL) ||
            !SetEvent(r.begin) || WaitForSingleObject(r.entered, 3000) ||
            RmEndSession(r.session) || RmStartSession(&next, 0, key) ||
            WaitForSingleObject(r.done, 3000) || RmEndSession(next)) break;
    }
    if (WaitForSingleObject(thread, 8000)) ExitProcess(5);
    GetExitCodeThread(thread, &code);
    CloseHandle(thread);
    CloseHandle(r.begin);
    CloseHandle(r.entered);
    CloseHandle(r.done);
    printf("reuse old=%u ended=%u\n", r.old, r.ended);
    return code || r.old + r.ended != 32;
}
#endif

int main(int argc, char **argv)
{
    WCHAR dir[MAX_PATH], file[MAX_PATH], copy[MAX_PATH], alias[MAX_PATH];
    WCHAR ka[CCH_RM_SESSION_KEY+1] = {0}, kb[CCH_RM_SESSION_KEY+1] = {0};
    DWORD a, b, pid = GetCurrentProcessId();
    RM_UNIQUE_PROCESS me = identity(GetCurrentProcess(), pid);
    if (argc == 3 && !strcmp(argv[1], "hold")) return hold(strtoul(argv[2], NULL, 10), FALSE);
    if (argc == 3 && !strcmp(argv[1], "load")) return hold(strtoul(argv[2], NULL, 10), TRUE);
    DWORD length = GetFullPathNameW(L"rm-files", MAX_PATH, dir, NULL);
    if (!me.dwProcessId || !length || length > MAX_PATH - 20 || !CreateDirectoryW(dir, NULL)) return 2;
    if (argc == 2 && (!strcmp(argv[1], "images") || !strcmp(argv[1], "image-pair")))
        return images(dir, &me, !strcmp(argv[1], "image-pair"));
    swprintf(file, MAX_PATH, L"%ls\\data.txt", dir);
    swprintf(alias, MAX_PATH, L"%ls\\alias.txt", dir);
    wcscpy(copy, file);
    HANDLE f = CreateFileW(file, GENERIC_WRITE, 0, NULL, CREATE_NEW, 0, NULL);
    if (f == INVALID_HANDLE_VALUE || !CloseHandle(f)) return 2;
    if (RmStartSession(&a, 0, ka) || RmStartSession(&b, 0, kb)) return 2;
    printf("sessions separate=%d keys=%d\n", a != b, *ka && *kb && wcscmp(ka, kb) != 0);
    LPCWSTR files[] = {copy, copy};
    printf("register=%lu\n", RmRegisterResources(a, 2, files, 0, NULL, 0, NULL));
    copy[0] = 0;
    list(a, "closed", &me);
    int result = 0;
    if (argc == 2 && !strcmp(argv[1], "pair")) result = pair(a, dir, FALSE);
    if (!CreateHardLinkW(alias, file, NULL)) return 2;
    f = CreateFileW(alias, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return 2;
    list(a, "alias", &me);
    CloseHandle(f);
    DeleteFileW(alias);
    f = CreateFileW(file, GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return 2;
    list(a, "open", &me);
    HANDLE duplicate;
    if (!DuplicateHandle(GetCurrentProcess(), f, GetCurrentProcess(), &duplicate, 0, FALSE, DUPLICATE_SAME_ACCESS))
        return 2;
    list(b, "isolated", &me);
    CloseHandle(f);
    list(a, "duplicate", &me);
    CloseHandle(duplicate);
    list(a, "released", &me);
    RM_UNIQUE_PROCESS app = me;
    app.ProcessStartTime.dwLowDateTime ^= 1;
    printf("stale=%lu\n", RmRegisterResources(a, 0, NULL, 1, &app, 0, NULL));
    list(a, "wrongtime", &me);
    app = me;
    printf("app=%lu\n", RmRegisterResources(a, 0, NULL, 1, &app, 0, NULL));
    app.dwProcessId = 0;
    list(a, "explicit", &me);
    f = CreateFileW(file, GENERIC_READ, FILE_SHARE_READ, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return 2;
    list(a, "combined", &me);
#ifdef KEAINIE_RM_TEST
    if (reuse(file, me)) return 5;
#endif
    CloseHandle(f);
    printf("end=%lu\n", RmEndSession(a));
    list(a, "ended", &me);
    list(b, "other", &me);
    LPCWSTR folder = dir;
    printf("folder=%lu\n", RmRegisterResources(b, 1, &folder, 0, NULL, 0, NULL));
    list(b, "directory", &me);
    if (RmEndSession(b) || !DeleteFileW(file) || !RemoveDirectoryW(dir)) return 2;
    return result;
}
