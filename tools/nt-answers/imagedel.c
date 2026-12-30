/* SPDX-License-Identifier: MIT
 * 据微软 CreateFileMappingW、MapViewOfFile、FILE_DISPOSITION_INFORMATION_EX 和 MoveFileExW。
 * 补 deleting.c：只剩视图、映像不能执行、直接设删除、关时删和换文件。
 * 在自己新建的临时目录里映射本题的副本，每种问法重新拷。库：-lntdll */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <wchar.h>

static DWORD error(BOOL ok) { return ok ? 0 : GetLastError(); }

static DWORD look(const WCHAR *path)
{
    return error(GetFileAttributesW(path) != INVALID_FILE_ATTRIBUTES);
}

static int clear_file(const WCHAR *path)
{
    return DeleteFileW(path) || GetLastError() == ERROR_FILE_NOT_FOUND;
}

static int ask(const WCHAR *me, const WCHAR *path, const WCHAR *next, DWORD kind, int keep, int op)
{
    if (!CopyFileW(me, path, TRUE)) return 0;
    HANDLE f = CreateFileW(path, GENERIC_READ | GENERIC_EXECUTE, 7, NULL, OPEN_EXISTING, 0, NULL);
    if (f == INVALID_HANDLE_VALUE) return 0;
    HANDLE map = CreateFileMappingW(f, NULL, PAGE_READONLY | kind, 0, 0, NULL);
    CloseHandle(f);
    if (!map) return 0;
    void *view = keep ? MapViewOfFile(map, FILE_MAP_READ, 0, 0, 0) : NULL;
    if (keep && !view) { CloseHandle(map); return 0; }
    if (keep == 2) { CloseHandle(map); map = NULL; }

    DWORD win = 0;
    IO_STATUS_BLOCK io;
    memset(&io, 0x55, sizeof(io));
    NTSTATUS status = (NTSTATUS)0x55555555;
    int ok = 1;
    if (op == 0) {
        win = error(DeleteFileW(path));
    } else if (op == 1) {
        ok = CopyFileW(me, next, TRUE);
        if (ok) win = error(MoveFileExW(next, path, MOVEFILE_REPLACE_EXISTING));
    } else {
        DWORD flags = op == 2 ? FILE_FLAG_DELETE_ON_CLOSE : 0;
        HANDLE del = CreateFileW(path, DELETE | SYNCHRONIZE, 7, NULL, OPEN_EXISTING, flags, NULL);
        win = error(del != INVALID_HANDLE_VALUE);
        if (!win) {
            if (op >= 3) {
                ULONG bits = op == 5 ? 3 : op == 6 ? 7 : 1;
                status = NtSetInformationFile(del, &io, &bits, op == 3 ? 1 : sizeof(bits),
                                              (FILE_INFORMATION_CLASS)(op == 3 ? 13 : 64));
            }
            CloseHandle(del);
        }
    }
    DWORD held = look(path), source = look(next);
    if (view && !UnmapViewOfFile(view)) ok = 0;
    if (map && !CloseHandle(map)) ok = 0;
    DWORD after = look(path);
    DWORD cleanup = error(DeleteFileW(path));
    printf("ImageDel/%lx_%d_%d\twin=%lu nt=%08lx io=%08lx held=%lu src=%lu after=%lu cleanup=%lu\n",
           kind, keep, op, win, (ULONG)status, (ULONG)io.Status, held, source, after, cleanup);
    return clear_file(next) && (cleanup == 0 || cleanup == ERROR_FILE_NOT_FOUND) && ok;
}

int main(void)
{
    WCHAR me[MAX_PATH], temp[MAX_PATH], dir[MAX_PATH], path[MAX_PATH], next[MAX_PATH];
    DWORD n = GetModuleFileNameW(NULL, me, MAX_PATH);
    if (!n || n >= MAX_PATH) return 1;
    n = GetTempPathW(MAX_PATH, temp);
    if (!n || n > MAX_PATH - 40) return 1;
    swprintf(dir, MAX_PATH, L"%lsimagedel-%lu", temp, GetCurrentProcessId());
    swprintf(path, MAX_PATH, L"%ls\\old", dir);
    swprintf(next, MAX_PATH, L"%ls\\new", dir);
    if (!CreateDirectoryW(dir, NULL)) return 1;
    /* CreateFileMappingW 的 SEC_IMAGE_NO_EXECUTE 是 0x11000000。 */
    static const DWORD kinds[] = {0, SEC_IMAGE, 0x11000000};
    int ok = 1;
    for (size_t i = 0; ok && i < sizeof(kinds) / sizeof(*kinds); i++)
        for (int keep = 0; ok && keep < 3; keep++)
            for (int op = 0; ok && op < 7; op++)
                ok = ask(me, path, next, kinds[i], keep, op);
    clear_file(path);
    clear_file(next);
    return RemoveDirectoryW(dir) && ok ? 0 : 1;
}
