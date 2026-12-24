/* SPDX-License-Identifier: MIT
 * 盘符从哪来（文档「Naming Files, Paths, and Namespaces」的 NT Namespaces、「QueryDosDeviceW」「DefineDosDeviceW」「GetLogicalDrives」
 * 「GetLogicalDriveStringsW」「NtOpenDirectoryObject」「NtQueryDirectoryObject」「ZwOpenSymbolicLinkObject」「ZwQuerySymbolicLinkObject」）：
 * 「\??」「\DosDevices」「\GLOBAL??」三个写法打不打得开、里面有没有 C:、是哪一类、指到哪；NtQueryDirectoryObject 一次要一个、一次要一批、
 * 地方不够、接着问、从头问各答什么；DefineDosDevice 加一个盘符以后谁看得见。
 * 每台机器有几个盘、叫什么不一样：只打 C: 的，别的打有没有。window.c 在 main 前包含这个文件，probe_state() 以后调 probe_drives()。 */

typedef struct { USHORT Length, MaximumLength; PWSTR Buffer; } DRIVES_STRING;
typedef struct { ULONG Length; HANDLE RootDirectory; DRIVES_STRING *ObjectName; ULONG Attributes; void *Sd, *Qos; } DRIVES_ATTRIBUTES;
typedef struct { DRIVES_STRING Name, TypeName; } DRIVES_ENTRY;
typedef LONG (WINAPI *drives_open_fn)(HANDLE *, ACCESS_MASK, DRIVES_ATTRIBUTES *);
typedef LONG (WINAPI *drives_query_fn)(HANDLE, void *, ULONG, BOOLEAN, BOOLEAN, ULONG *, ULONG *);
typedef LONG (WINAPI *drives_link_fn)(HANDLE, DRIVES_STRING *, ULONG *);
typedef LONG (WINAPI *drives_close_fn)(HANDLE);
static drives_open_fn drives_open_directory, drives_open_link;
static drives_query_fn drives_query;
static drives_link_fn drives_read_link;
static drives_close_fn drives_close;

static LONG drives_open(drives_open_fn open, HANDLE *h, ACCESS_MASK access, HANDLE root, const WCHAR *path, ULONG flags)
{
    DRIVES_STRING name; DRIVES_ATTRIBUTES o = {0};
    name.Buffer = (PWSTR)path; name.Length = (USHORT)(lstrlenW(path) * 2); name.MaximumLength = name.Length + 2;
    o.Length = sizeof(o); o.RootDirectory = root; o.ObjectName = &name; o.Attributes = flags; *h = NULL;
    return open(h, access, &o);
}

/* 指到哪：\Device\HarddiskVolume3 这种每台机器号不一样，数字打成 N */
static void drives_target(const WCHAR *t, int n)
{
    int i, digits = 0;
    for (i = 0; i < n; i++) {
        if (t[i] >= '0' && t[i] <= '9') { if (!digits) printf("N"); digits = 1; continue; }
        digits = 0; printf("%c", t[i] < 128 ? (char)t[i] : '?');
    }
}

static void drives_link(const char *id, const WCHAR *path, ULONG flags)
{
    HANDLE h; WCHAR text[300]; DRIVES_STRING t; ULONG got = 0; LONG s = drives_open(drives_open_link, &h, 1, NULL, path, flags);
    printf("Window/drives_link_%s\topen=%08lX", id, (unsigned long)s);
    if (s >= 0) {
        t.Buffer = text; t.Length = 0; t.MaximumLength = sizeof(text);
        s = drives_read_link(h, &t, &got);
        printf(" read=%08lX length=%s need=%d to=", (unsigned long)s, t.Length ? "some" : "0", (int)got - (int)t.Length);
        if (s >= 0) drives_target(text, t.Length / 2);
        drives_close(h);
    }
    printf("\n");
}

/* 打开目录，一次一个问完：几回、有没有 C:、有没有名字不是盘符的、类型都是什么、最后答什么 */
static void drives_list(const char *id, const WCHAR *path)
{
    HANDLE h; ULONG context = 0, need = 0; int n = 0, c = 0, letters = 0, others = 0, links = 0, directories = 0; char buffer[2048]; LONG s;
    s = drives_open(drives_open_directory, &h, 1, NULL, path, 0x40);
    printf("Window/drives_list_%s\topen=%08lX", id, (unsigned long)s);
    if (s < 0) { printf("\n"); return; }
    for (;;) {
        DRIVES_ENTRY *e = (DRIVES_ENTRY *)buffer;
        s = drives_query(h, buffer, sizeof(buffer), TRUE, n == 0, &context, &need);
        if (s != 0 || n > 5000) break;
        if (context != (ULONG)n + 1) printf(" context=%lu@%d", context, n);
        n++;
        if (e->Name.Length == 4 && e->Name.Buffer[1] == ':') { letters++; if (e->Name.Buffer[0] == 'C') c++; } else others++;
        if (e->TypeName.Length == 24 && !memcmp(e->TypeName.Buffer, L"SymbolicLink", 24)) links++;
        if (e->TypeName.Length == 18 && !memcmp(e->TypeName.Buffer, L"Directory", 18)) directories++;
        if (n == 1) printf(" first_need=%d name_at=%d type_at=%d name_max=%d type_max=%d next_zero=%d", (int)(need - e->Name.Length - e->TypeName.Length),
                           (int)((char *)e->Name.Buffer - buffer), (int)((char *)e->TypeName.Buffer - (char *)e->Name.Buffer) - e->Name.Length,
                           e->Name.MaximumLength - e->Name.Length, e->TypeName.MaximumLength - e->TypeName.Length, e[1].Name.Buffer == NULL && e[1].Name.Length == 0);
    }
    printf(" some=%d c=%d letters=%d others=%d all_links=%d directories=%d end=%08lX\n", n > 0, c, letters > 0, others > 0, links == n, directories, (unsigned long)s);
    drives_close(h);
}

static void probe_drives(void)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll"); HANDLE h; WCHAR text[600]; char buffer[8192]; ULONG context, need; LONG s; DWORD n, e, mask, i, count; BOOL ok;
    static WCHAR big[60000];
    drives_open_directory = (drives_open_fn)(void *)GetProcAddress(nt, "NtOpenDirectoryObject");
    drives_open_link = (drives_open_fn)(void *)GetProcAddress(nt, "NtOpenSymbolicLinkObject");
    drives_query = (drives_query_fn)(void *)GetProcAddress(nt, "NtQueryDirectoryObject");
    drives_read_link = (drives_link_fn)(void *)GetProcAddress(nt, "NtQuerySymbolicLinkObject");
    drives_close = (drives_close_fn)(void *)GetProcAddress(nt, "NtClose");
    drives_list("dosdevices", L"\\DosDevices");
    drives_list("question", L"\\??");
    drives_list("global", L"\\GLOBAL??");
    drives_list("question_slash", L"\\??\\");
    drives_list("root", L"\\");
    drives_list("device", L"\\Device");
    drives_link("dosdevices", L"\\DosDevices", 0x40);
    drives_link("question", L"\\??", 0x40);
    drives_link("global_global", L"\\GLOBAL??\\Global", 0x40);
    drives_link("question_global", L"\\??\\Global", 0x40);
    drives_link("globalroot", L"\\GLOBAL??\\GLOBALROOT", 0x40);
    drives_link("c", L"\\DosDevices\\C:", 0x40);
    drives_link("c_question", L"\\??\\C:", 0x40);
    drives_link("c_global", L"\\GLOBAL??\\C:", 0x40);
    drives_link("c_through_global", L"\\??\\Global\\C:", 0x40);
    drives_link("c_small", L"\\??\\c:", 0x40);
    drives_link("c_small_sensitive", L"\\??\\c:", 0);
    drives_link("c_slash", L"\\??\\C:\\", 0x40);
    drives_link("nul", L"\\??\\NUL", 0x40);
    drives_link("con", L"\\??\\CON", 0x40);
    drives_link("pipe", L"\\??\\PIPE", 0x40);
    drives_link("unc", L"\\??\\UNC", 0x40);
    drives_link("com9", L"\\??\\COM99", 0x40);
    drives_link("missing", L"\\??\\KeainieMissing", 0x40);
    drives_link("systemroot", L"\\SystemRoot", 0x40);
    /* 地方不够、一次一批、接着问、从头问 */
    s = drives_open(drives_open_directory, &h, 1, NULL, L"\\GLOBAL??", 0x40);
    if (s >= 0) {
        DRIVES_ENTRY *entry = (DRIVES_ENTRY *)buffer;
        context = 77; need = 0; s = drives_query(h, buffer, 8, TRUE, TRUE, &context, &need);
        printf("Window/drives_query_short\t%08lX context=%lu need_some=%d\n", (unsigned long)s, context, need > 8);
        context = 77; need = 0; s = drives_query(h, NULL, 0, TRUE, TRUE, &context, &need);
        printf("Window/drives_query_none\t%08lX context=%lu need_some=%d\n", (unsigned long)s, context, need > 8);
        context = 0; need = 0; s = drives_query(h, buffer, 700, FALSE, TRUE, &context, &need);
        for (count = 0; s >= 0 && count < 20 && entry[count].Name.Buffer; count++) {}
        printf("Window/drives_query_batch\t%08lX context_same=%d some=%d need_in=%d\n", (unsigned long)s, context == count, count > 1, need <= 700);
        i = context; s = drives_query(h, buffer, 700, FALSE, FALSE, &context, &need);
        for (count = 0; s >= 0 && count < 20 && entry[count].Name.Buffer; count++) {}
        printf("Window/drives_query_batch_next\t%08lX moved=%d\n", (unsigned long)s, context == i + count);
        s = drives_query(h, buffer, 8, FALSE, TRUE, &context, &need);
        printf("Window/drives_query_batch_short\t%08lX context=%lu need_some=%d\n", (unsigned long)s, context, need > 8);
        need = 0; s = drives_query(h, big, sizeof(big), FALSE, TRUE, &context, &need);
        printf("Window/drives_query_batch_all\t%08lX\n", (unsigned long)s);
        s = drives_query(h, big, sizeof(big), FALSE, FALSE, &context, &need);
        printf("Window/drives_query_batch_after\t%08lX\n", (unsigned long)s);
        context = 5000; s = drives_query(h, buffer, sizeof(buffer), TRUE, FALSE, &context, &need);
        printf("Window/drives_query_beyond\t%08lX context=%lu\n", (unsigned long)s, context);
        s = drives_query(h, buffer, sizeof(buffer), TRUE, TRUE, NULL, &need);
        printf("Window/drives_query_no_context\t%08lX\n", (unsigned long)s);
        context = 0; s = drives_query(h, buffer, sizeof(buffer), TRUE, TRUE, &context, NULL);
        printf("Window/drives_query_no_need\t%08lX\n", (unsigned long)s);
        drives_close(h);
        s = drives_open(drives_open_directory, &h, 2, NULL, L"\\GLOBAL??", 0x40); /* 只有 DIRECTORY_TRAVERSE */
        printf("Window/drives_query_no_access\topen=%08lX", (unsigned long)s);
        if (s >= 0) { context = 0; s = drives_query(h, buffer, sizeof(buffer), TRUE, TRUE, &context, &need); printf(" query=%08lX", (unsigned long)s); drives_close(h); }
        printf("\n");
    }
    h = CreateEventW(NULL, 0, 0, NULL); context = 0; s = drives_query(h, buffer, sizeof(buffer), TRUE, TRUE, &context, &need);
    printf("Window/drives_query_event\t%08lX\n", (unsigned long)s); CloseHandle(h);
    /* Win32 那几个 */
    mask = GetLogicalDrives(); n = GetLogicalDriveStringsW(600, text);
    for (count = 0, i = 0; i < 26; i++) count += mask >> i & 1;
    printf("Window/drives_mask\tc=%d strings=%d first=%ls type=%u\n", (mask & 4) != 0, n == count * 4, text, GetDriveTypeW(L"C:\\"));
    SetLastError(0); n = QueryDosDeviceW(L"C:", text, 600); e = GetLastError();
    printf("Window/drives_dos_c\textra=%d err=%lu to=", n ? (int)n - lstrlenW(text) : -1, e); drives_target(text, n ? lstrlenW(text) : 0); printf("\n");
    SetLastError(0); n = QueryDosDeviceW(L"C:\\", text, 600); e = GetLastError(); printf("Window/drives_dos_slash\tn=%lu err=%lu\n", n, e);
    SetLastError(0); n = QueryDosDeviceW(L"C:", text, 3); e = GetLastError(); printf("Window/drives_dos_short\tn=%lu err=%lu\n", n, e);
    SetLastError(0); n = QueryDosDeviceW(L"KeainieMissing", text, 600); e = GetLastError(); printf("Window/drives_dos_missing\tn=%lu err=%lu\n", n, e);
    n = QueryDosDeviceW(NULL, big, 60000);
    { int c = 0, nul = 0, pipe = 0; WCHAR *p; for (p = big; n && *p; p += lstrlenW(p) + 1) { c += !lstrcmpW(p, L"C:"); nul += !lstrcmpW(p, L"NUL"); pipe += !lstrcmpW(p, L"PIPE"); }
      printf("Window/drives_dos_all\tsome=%d c=%d nul=%d pipe=%d end=%d\n", n > 0, c, nul, pipe, n ? (int)(p - big) + 1 - (int)n : -1); }
    /* 加一个盘符（subst 就是这样做的），再拿掉 */
    GetTempPathW(300, text); n = lstrlenW(text); if (n && text[n - 1] == '\\') text[n - 1] = 0;
    for (i = 25; i > 3 && (GetLogicalDrives() >> i & 1); i--) {}
    { WCHAR drive[] = L"?:", root[] = L"?:\\"; drive[0] = root[0] = (WCHAR)('A' + i);
      ok = DefineDosDeviceW(0, drive, text); e = GetLastError();
      printf("Window/drives_define\tok=%d mask=%d type=%u", ok, (int)(GetLogicalDrives() >> i & 1), GetDriveTypeW(root));
      n = QueryDosDeviceW(drive, big, 600); printf(" prefix=%d exists=%d", n && !wcsncmp(big, L"\\??\\", 4), GetFileAttributesW(root) != INVALID_FILE_ATTRIBUTES);
      ok = DefineDosDeviceW(DDD_REMOVE_DEFINITION, drive, NULL); printf(" removed=%d mask=%d\n", ok, (int)(GetLogicalDrives() >> i & 1));
      SetLastError(0); ok = DefineDosDeviceW(DDD_REMOVE_DEFINITION, drive, NULL); e = GetLastError(); printf("Window/drives_remove_again\tok=%d err=%lu\n", ok, e); }
}
