/* SPDX-License-Identifier: MIT
 * 管道的名字：GetFileInformationByHandleEx(FileNameInfo)、NtQueryInformationFile 第 9 类，两头、无名的、断开以后、房间不够 */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
typedef NTSTATUS(NTAPI *QF)(HANDLE, IO_STATUS_BLOCK *, void *, ULONG, ULONG);
static QF qf;
static void raw(const char *id, HANDLE h, ULONG cls, ULONG room)
{
    BYTE b[1024]; IO_STATUS_BLOCK io; ULONG i; WCHAR out[400]; ULONG n = 0;
    memset(b, 0xa5, sizeof(b)); memset(&io, 0xa5, sizeof(io));
    NTSTATUS s = qf(h, &io, b, room, cls);
    ULONG len = *(ULONG *)b; ULONG at = cls == 18 ? 96 : 0; if (cls == 18) len = *(ULONG *)(b + 96);
    for (i = at + 4; i + 1 < room && n < 300; i += 2) { WCHAR c = *(WCHAR *)(b + i); if (c == 0xa5a5) break; out[n++] = c; }
    out[n] = 0;
    printf("%s\t%08lX iosb=%08lx info=%lx len=%lx name=", id, (unsigned long)s, (unsigned long)io.Status, (unsigned long)io.Information, len);
    for (i = 0; i < n; i++) printf("%c", out[i] < 0x20 || out[i] > 0x7e ? '?' : out[i]);
    printf("|\n");
}
static void hide(WCHAR *w) { for (; *w; w++) if (*w >= '0' && *w <= '9') *w = '9'; }
static void ex(const char *id, HANDLE h, DWORD room)
{
    BYTE b[1024]; memset(b, 0xa5, sizeof(b)); SetLastError(0);
    BOOL ok = GetFileInformationByHandleEx(h, FileNameInfo, b, room); DWORD e = GetLastError();
    FILE_NAME_INFO *f = (FILE_NAME_INFO *)b; WCHAR n[300] = {0};
    if (ok) { memcpy(n, f->FileName, f->FileNameLength < 590 ? f->FileNameLength : 590); }
    printf("%s\tok=%d error=%lu len=%lx name=%ls\n", id, ok, e, ok ? f->FileNameLength : 0, n);
}
int main(int argc, char **argv)
{
    qf = (QF)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryInformationFile");
    if (argc > 2) { HANDLE h = (HANDLE)(ULONG_PTR)strtoull(argv[2], 0, 16); raw("Pipe/name_in_child", h, 9, 600); ex("Pipe/name_ex_in_child", h, 528); return 0; }
    SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, TRUE };
    HANDLE s = CreateNamedPipeW(L"\\\\.\\pipe\\KeainieName.A\\b", PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, 0, 2, 512, 512, 0, &sa);
    printf("made=%d\n", s != INVALID_HANDLE_VALUE);
    raw("Pipe/name_listening", s, 9, 600);
    HANDLE c = CreateFileW(L"\\\\.\\pipe\\keainiename.a\\B", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL);
    raw("Pipe/name_server", s, 9, 600); raw("Pipe/name_client", c, 9, 600); ex("Pipe/name_ex_server", s, 528); ex("Pipe/name_ex_client", c, 528);
    raw("Pipe/name_room_4", s, 9, 4); raw("Pipe/name_room_7", s, 9, 7); raw("Pipe/name_room_8", s, 9, 8); raw("Pipe/name_room_9", s, 9, 9); raw("Pipe/name_room_c", s, 9, 12);
    ex("Pipe/name_ex_room_8", s, 8); ex("Pipe/name_ex_room_10", s, 16);
    raw("Pipe/all", s, 18, 600); raw("Pipe/all_client", c, 18, 600); raw("Pipe/normalized_name", s, 48, 600);
    WCHAR p[300] = {0}; SetLastError(0); DWORD n = GetFinalPathNameByHandleW(s, p, 300, 0); printf("Pipe/final_path\tn=%lu error=%lu %ls\n", n, GetLastError(), p);
    p[0] = 0; SetLastError(0); n = GetFinalPathNameByHandleW(s, p, 300, VOLUME_NAME_NT); printf("Pipe/final_path_nt\tn=%lu error=%lu %ls\n", n, GetLastError(), p);
    p[0] = 0; SetLastError(0); n = GetFinalPathNameByHandleW(s, p, 300, VOLUME_NAME_NONE); printf("Pipe/final_path_none\tn=%lu error=%lu %ls\n", n, GetLastError(), p);
    WCHAR cmd[600], exe[300]; GetModuleFileNameW(NULL, exe, 300); swprintf(cmd, 600, L"\"%ls\" child %llx", exe, (unsigned long long)(ULONG_PTR)s);
    STARTUPINFOW si = { sizeof(si) }; PROCESS_INFORMATION pi; fflush(stdout);
    if (CreateProcessW(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { WaitForSingleObject(pi.hProcess, 10000); }
    CloseHandle(c); raw("Pipe/name_after_client_left", s, 9, 600);
    DisconnectNamedPipe(s); raw("Pipe/name_disconnected", s, 9, 600);
    HANDLE s2 = CreateNamedPipeW(L"\\\\.\\pipe\\KEAINIEname.A\\b", PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED, 0, 2, 512, 512, 0, &sa);
    raw("Pipe/name_second_instance", s2, 9, 600);
    HANDLE w = CreateFileW(L"\\\\.\\pipe\\keainiename.a\\B", GENERIC_READ | GENERIC_WRITE, 0, NULL, OPEN_EXISTING, 0, NULL); raw("Pipe/name_client_2", w, 9, 600);
    CloseHandle(s2); CloseHandle(s); raw("Pipe/name_after_server_left", w, 9, 600);
    HANDLE r1, w1; CreatePipe(&r1, &w1, NULL, 0);
    for (int i = 0; i < 2; i++) { BYTE b[600]; IO_STATUS_BLOCK io; NTSTATUS q = qf(i ? w1 : r1, &io, b, 600, 9); WCHAR t[200] = {0}; ULONG l = *(ULONG *)b; if (q >= 0 && l < 398) memcpy(t, b + 4, l); hide(t); printf("Pipe/name_anonymous_%d\t%08lX %ls\n", i, (unsigned long)q, t); }
    DWORD fl = 0, oq = 0, iq = 0, mx = 0; BOOL ok = GetNamedPipeInfo(w, &fl, &oq, &iq, &mx); printf("Pipe/info_client\tok=%d flags=%lx out=%lx in=%lx max=%lu e=%lu\n", ok, fl, oq, iq, mx, ok ? 0 : GetLastError());
    return 0;
}
