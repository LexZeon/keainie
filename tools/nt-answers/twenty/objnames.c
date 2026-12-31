/* 问每一种句柄叫什么名字：NtQueryObject 的第 1 类（公开文档 ZwQueryObject、OBJECT_NAME_INFORMATION）。
 * 每行：什么句柄、答什么、说要多少字节、名字。会话号、卷号、用户的 SID 换成记号，两台机器能逐字比。
 * SPDX-License-Identifier: MIT */
#include <windows.h>
#include <winternl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <wchar.h>

typedef NTSTATUS (NTAPI *query_fn)(HANDLE, int, void *, ULONG, ULONG *);
static query_fn query;

static void swap_text(char *s, const char *from, const char *to)   /* from 后面的一段数字换成 to */
{
    char *p = strstr(s, from), rest[600]; size_t n;
    if (!p) return;
    p += strlen(from); n = strspn(p, "0123456789"); if (!n) return;
    strcpy(rest, p + n); strcpy(p, to); strcat(p, rest);
}

static void show(const char *what, HANDLE h)
{
    union { UNICODE_STRING name; BYTE room[2048]; } b; ULONG need = 0xdead; NTSTATUS st; char text[600] = ""; char *p;
    memset(&b, 0xcc, sizeof b);
    st = query(h, 1, &b, sizeof b, &need);
    if (st) { printf("%-28s %08lx\n", what, (unsigned long)st); return; }
    if (b.name.Length) WideCharToMultiByte(CP_UTF8, 0, b.name.Buffer, b.name.Length / 2, text, sizeof text - 1, NULL, NULL);
    swap_text(text, "HarddiskVolume", "<n>"); swap_text(text, "\\Sessions\\", "<s>"); swap_text(text, "Global\\Session", "<s>");
    if ((p = strstr(text, "S-1-5-21-"))) { char *e = strchr(p, '\\'); char rest[600]; strcpy(rest, e ? e : ""); strcpy(p, "<sid>"); strcat(p, rest); }
    if ((p = strstr(text, "<sid>"))) CharLowerA(p);   /* 用户那半边的大小写各台不一样 */
    printf("%-28s ok need %+d max %+d %s%s \"%s\"\n", what, (int)(need - sizeof(UNICODE_STRING) - b.name.Length), b.name.MaximumLength - b.name.Length,
        !b.name.Buffer ? "no text" : (BYTE *)b.name.Buffer == b.room + sizeof(UNICODE_STRING) ? "right after" : "elsewhere",
        b.name.Buffer && b.name.Buffer[b.name.Length / 2] ? " no end" : "", text);
}

static void sizes(const char *what, HANDLE h)
{
    static const int less[] = { 0, 1, 2, 3, 18, 1000 }; ULONG full = 0, need; int i; BYTE b[2048];
    query(h, 1, b, sizeof b, &full);
    for (i = 0; i < 6; i++) {
        ULONG n = less[i] == 1000 ? 0 : less[i] == 18 ? sizeof(UNICODE_STRING) : full - less[i]; NTSTATUS st; int k, wrote = 0;
        memset(b, 0xcc, sizeof b); need = 0xdead; st = query(h, 1, b, n, &need);
        for (k = 0; k < (int)sizeof b; k++) wrote += b[k] != 0xcc;
        printf("%s, %s: %08lx need %s wrote %s\n", what, less[i] == 1000 ? "nothing" : less[i] == 18 ? "the head" : less[i] ? "less" : "just enough", (unsigned long)st,
            need == full ? "all" : need == 0xdead ? "untouched" : "other", !wrote ? "nothing" : wrote > 16 ? "much" : "a little");
    }
    printf("%s, no place for the size: %08lx\n", what, (unsigned long)query(h, 1, b, sizeof b, NULL));
}

int main(int argc, char **argv)
{
    HMODULE nt = GetModuleHandleA("ntdll.dll"); HANDLE a, b, named; HKEY key; char path[MAX_PATH];
    OBJECT_ATTRIBUTES oa; UNICODE_STRING us; HMODULE dc; DWORD i;
    NTSTATUS (NTAPI *open_dir)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *) = (void *)GetProcAddress(nt, "NtOpenDirectoryObject");
    NTSTATUS (NTAPI *make_keyed)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *, ULONG) = (void *)GetProcAddress(nt, "NtCreateKeyedEvent");
    NTSTATUS (NTAPI *open_link)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *) = (void *)GetProcAddress(nt, "NtOpenSymbolicLinkObject");
    NTSTATUS (NTAPI *open_event)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *) = (void *)GetProcAddress(nt, "NtOpenEvent");
    NTSTATUS (NTAPI *open_key)(HANDLE *, ACCESS_MASK, OBJECT_ATTRIBUTES *) = (void *)GetProcAddress(nt, "NtOpenKey");
    query = (query_fn)GetProcAddress(nt, "NtQueryObject"); setvbuf(stdout, NULL, _IONBF, 0);
    if (argc > 4) {   /* 另一个进程：继承来的，和自己打开的 */
        show("another process, handed", (HANDLE)(ULONG_PTR)atoi(argv[1])); show("another process, a section", (HANDLE)(ULONG_PTR)atoi(argv[2]));
        show("another process, a key", (HANDLE)(ULONG_PTR)atoi(argv[3])); show("another process, no name", (HANDLE)(ULONG_PTR)atoi(argv[4]));
        show("another process, opened", OpenEventW(SYNCHRONIZE, FALSE, L"objnames event"));
        RtlInitUnicodeString(&us, L"\\basenamedobjects\\OBJNAMES EVENT 3"); InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE, NULL, NULL);
        show("another process, in capitals", open_event && !open_event(&a, SYNCHRONIZE, &oa) ? a : NULL); return 0;
    }

    show("event", CreateEventW(NULL, 0, 0, NULL));
    show("event, named", named = CreateEventW(NULL, 0, 0, L"objnames event"));
    show("event, Local", CreateEventW(NULL, 0, 0, L"Local\\objnames event 2"));
    show("event, Global", CreateEventW(NULL, 0, 0, L"Global\\objnames event 3"));
    RtlInitUnicodeString(&us, L"\\basenamedobjects\\OBJNAMES EVENT 3"); InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE, NULL, NULL);
    show("event, in capitals", open_event && !open_event(&a, SYNCHRONIZE, &oa) ? a : NULL);
    show("event, only to wait on", OpenEventW(SYNCHRONIZE, FALSE, L"objnames event"));
    DuplicateHandle(GetCurrentProcess(), named, GetCurrentProcess(), &a, 0, FALSE, DUPLICATE_SAME_ACCESS); show("event, a copy", a);
    show("mutex", CreateMutexW(NULL, 0, NULL)); show("mutex, named", CreateMutexW(NULL, 0, L"objnames mutex"));
    show("semaphore", CreateSemaphoreW(NULL, 0, 1, NULL)); show("semaphore, named", CreateSemaphoreW(NULL, 0, 1, L"objnames semaphore"));
    show("timer", CreateWaitableTimerW(NULL, 0, NULL)); show("timer, named", CreateWaitableTimerW(NULL, 0, L"objnames timer"));
    show("section", CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, NULL));
    show("section, named", CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, L"objnames section"));
    show("job", CreateJobObjectW(NULL, NULL)); show("job, named", CreateJobObjectW(NULL, L"objnames job"));
    show("completion port", CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 0));
    if (make_keyed && !make_keyed(&a, GENERIC_READ | GENERIC_WRITE, NULL, 0)) show("keyed event", a);
    DuplicateHandle(GetCurrentProcess(), GetCurrentProcess(), GetCurrentProcess(), &a, 0, FALSE, DUPLICATE_SAME_ACCESS); show("process", a);
    DuplicateHandle(GetCurrentProcess(), GetCurrentThread(), GetCurrentProcess(), &a, 0, FALSE, DUPLICATE_SAME_ACCESS); show("thread", a);
    show("process, the short way", GetCurrentProcess()); show("thread, the short way", GetCurrentThread());
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &a); show("token", a);

    RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\microsoft\\Windows", 0, KEY_READ | KEY_WOW64_64KEY, &key); show("key", key);
    RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft", 0, KEY_READ | KEY_WOW64_32KEY, &key); show("key, the 32-bit half", key);
    RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SYSTEM\\CurrentControlSet\\Control", 0, KEY_READ, &key); show("key, through a link", key);
    RegOpenKeyExW(HKEY_CURRENT_USER, L"Software", 0, KEY_READ, &key); show("key, the user's", key);
    RegOpenKeyExW(HKEY_CLASSES_ROOT, L".txt", 0, KEY_READ, &key); show("key, a class", key);
    { static const WCHAR *const tops[] = { L"\\Registry", L"\\registry\\machine", L"\\REGISTRY\\user", L"\\Registry\\Machine\\software" }; int k;
      for (k = 0; k < 4; k++) { RtlInitUnicodeString(&us, tops[k]); InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE, NULL, NULL); show("key, near the top", open_key(&a, KEY_READ, &oa) ? NULL : a); } }
    RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\ObjNames Key\\Below", 0, NULL, 0, KEY_ALL_ACCESS, NULL, &key, NULL); show("key, just made", key);
    RegDeleteKeyW(key, L""); show("key, gone", key);
    RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\ObjNames Key");

    show("window station", GetProcessWindowStation()); show("desktop", GetThreadDesktop(GetCurrentThreadId()));
    CreatePipe(&a, &b, NULL, 0); { ULONG n; BYTE r[1024]; NTSTATUS st = query(a, 1, r, sizeof r, &n); UNICODE_STRING *u = (void *)r;
        printf("%-28s %08lx %d\n", "a pipe, unnamed", (unsigned long)st, !st && u->Length > 34 && !wcsncmp(u->Buffer, L"\\Device\\NamedPipe", 17)); }
    show("a pipe, named", CreateNamedPipeW(L"\\\\.\\pipe\\objnames pipe", PIPE_ACCESS_DUPLEX, 0, 1, 512, 512, 0, NULL));
    show("NUL", CreateFileW(L"NUL", GENERIC_READ, 0, NULL, OPEN_EXISTING, 0, NULL));
    GetWindowsDirectoryA(path, sizeof path);
    show("a folder", CreateFileA(path, GENERIC_READ, FILE_SHARE_READ | FILE_SHARE_WRITE, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL));

    RtlInitUnicodeString(&us, L"\\KnownDlls"); InitializeObjectAttributes(&oa, &us, OBJ_CASE_INSENSITIVE, NULL, NULL);
    if (open_dir && !open_dir(&a, 1, &oa)) show("a directory", a);
    RtlInitUnicodeString(&us, L"\\knowndlls"); if (open_dir && !open_dir(&a, 1, &oa)) show("a directory, small letters", a);
    RtlInitUnicodeString(&us, L"\\"); if (open_dir && !open_dir(&a, 1, &oa)) show("the root", a);
    RtlInitUnicodeString(&us, L"\\KnownDlls\\KnownDllPath"); if (open_link && !open_link(&a, 1, &oa)) show("a link", a);

    if ((dc = LoadLibraryA("dcomp.dll"))) {
        HRESULT (WINAPI *surface)(DWORD, SECURITY_ATTRIBUTES *, HANDLE *) = (void *)GetProcAddress(dc, "DCompositionCreateSurfaceHandle");
        HRESULT (WINAPI *shared)(HANDLE *) = (void *)GetProcAddress(dc, (char *)1040);
        if (surface && !surface(3, NULL, &a)) show("a surface to compose", a);
        if (shared && !shared(&a)) show("a visual to share", a);
    }
    show("nothing", NULL); show("no such handle", (HANDLE)0x7ffc);
    { HANDLE c = CreateEventW(NULL, 0, 0, NULL); CloseHandle(c); show("closed", c); }
    sizes("named", named); sizes("unnamed", CreateEventW(NULL, 0, 0, NULL));
    RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"SOFTWARE\\Microsoft", 0, KEY_READ | KEY_WOW64_64KEY, &key); sizes("a key", key);
    for (i = 1; i < 9; i *= 2) { static union { ULONGLONG at; BYTE r[1024]; } r; printf("%lu off: %08lx\n", i, (unsigned long)query(named, 1, r.r + i, 1000, NULL)); }
    printf("nowhere to put it: %08lx, %08lx\n", (unsigned long)query(named, 1, NULL, 1000, NULL), (unsigned long)query(NULL, 1, NULL, 1000, NULL));
    { HANDLE s = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, L"objnames section 2"), h[4]; char cmd[MAX_PATH + 80]; STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi;
      DuplicateHandle(GetCurrentProcess(), named, GetCurrentProcess(), &h[0], 0, TRUE, DUPLICATE_SAME_ACCESS); DuplicateHandle(GetCurrentProcess(), s, GetCurrentProcess(), &h[1], 0, TRUE, DUPLICATE_SAME_ACCESS);
      DuplicateHandle(GetCurrentProcess(), key, GetCurrentProcess(), &h[2], 0, TRUE, DUPLICATE_SAME_ACCESS); DuplicateHandle(GetCurrentProcess(), CreateEventW(NULL, 0, 0, NULL), GetCurrentProcess(), &h[3], 0, TRUE, DUPLICATE_SAME_ACCESS);
      GetModuleFileNameA(NULL, path, sizeof path); sprintf(cmd, "\"%s\" %d %d %d %d", path, (int)(ULONG_PTR)h[0], (int)(ULONG_PTR)h[1], (int)(ULONG_PTR)h[2], (int)(ULONG_PTR)h[3]);
      if (CreateProcessA(NULL, cmd, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) WaitForSingleObject(pi.hProcess, 20000); }
    return 0;
}
