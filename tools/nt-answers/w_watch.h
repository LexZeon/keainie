/* SPDX-License-Identifier: MIT
 * 盯着一个文件夹（文档「ReadDirectoryChangesW」「FindFirstChangeNotificationW」「FindNextChangeNotification」「FILE_NOTIFY_INFORMATION」
 * 「NtNotifyChangeDirectoryFile」（[MS-FSA] 2.1.5.11、ZwNotifyChangeDirectoryFile））：新建、改、改名、删各报什么，一回接一回要的时候中间的丢不丢，
 * 地方不够、不给地方、关掉、取消、盯着的文件夹没了各答什么。同一样连着报几回的只打一回（写一次报一次还是两次不一定）。
 * window.c 在 main 前包含这个文件，probe_dibpal() 以后调 probe_watch()。 */

typedef struct { union { LONG Status; void *Pointer; } u; ULONG_PTR Information; } WATCH_IOSB;
typedef LONG (WINAPI *watch_fn)(HANDLE, HANDLE, void *, void *, WATCH_IOSB *, void *, ULONG, ULONG, BOOLEAN);
static watch_fn watch_notify;
static WCHAR watch_root[MAX_PATH];
#define WATCH_ALL (FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE)

static const WCHAR *watch_path(const WCHAR *name)
{
    static WCHAR out[4][MAX_PATH]; static int turn; WCHAR *p = out[turn = (turn + 1) % 4];
    lstrcpyW(p, watch_root); if (*name) { lstrcatW(p, L"\\"); lstrcatW(p, name); } return p;
}

static HANDLE watch_open(DWORD access, DWORD flags)
{
    return CreateFileW(watch_root, access, FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | flags, NULL);
}

static void watch_write(const WCHAR *name, int bytes)
{
    DWORD n; char some[64] = {0}; HANDLE h = CreateFileW(watch_path(name), GENERIC_WRITE, 7, NULL, OPEN_ALWAYS, 0, NULL);
    SetFilePointer(h, 0, NULL, FILE_END); if (bytes) WriteFile(h, some, bytes, &n, NULL); CloseHandle(h);
}

/* 一批记录打成「号:名字」 */
static void watch_print(const char *buffer, ULONG_PTR bytes, char *last, size_t room)
{
    const FILE_NOTIFY_INFORMATION *e = (const FILE_NOTIFY_INFORMATION *)buffer; char text[300]; int i, n;
    if (!bytes) { printf(" (0)"); return; }
    for (;;) {
        n = snprintf(text, sizeof(text), "%lu:", e->Action);
        for (i = 0; i < (int)e->FileNameLength / 2 && n < 298; i++) text[n++] = e->FileName[i] < 128 ? (char)e->FileName[i] : '?';
        text[n] = 0;
        if (strcmp(text, last)) printf(" %s", text);
        snprintf(last, room, "%s", text);
        if (!e->NextEntryOffset) break;
        e = (const FILE_NOTIFY_INFORMATION *)((const char *)e + e->NextEntryOffset);
    }
}

typedef void (*watch_act)(void);
static void watch_do_create(void) { watch_write(L"a.txt", 0); }
static void watch_do_create_full(void) { watch_write(L"full.txt", 9); }
static void watch_do_write(void) { watch_write(L"a.txt", 5); }
static void watch_do_rename(void) { MoveFileW(watch_path(L"a.txt"), watch_path(L"b.txt")); }
static void watch_do_replace(void) { MoveFileExW(watch_path(L"full.txt"), watch_path(L"b.txt"), MOVEFILE_REPLACE_EXISTING); }
static void watch_do_delete(void) { DeleteFileW(watch_path(L"b.txt")); }
static void watch_do_folder(void) { CreateDirectoryW(watch_path(L"inner"), NULL); }
static void watch_do_inside(void) { watch_write(L"inner\\c.txt", 3); }
static void watch_do_move_in(void) { MoveFileW(watch_path(L"inner\\c.txt"), watch_path(L"c.txt")); }
static void watch_do_move_out(void) { MoveFileW(watch_path(L"c.txt"), watch_path(L"inner\\d.txt")); }
static void watch_do_attributes(void) { SetFileAttributesW(watch_path(L"inner\\d.txt"), FILE_ATTRIBUTE_READONLY); SetFileAttributesW(watch_path(L"inner\\d.txt"), FILE_ATTRIBUTE_NORMAL); }
static void watch_do_clean(void) { DeleteFileW(watch_path(L"inner\\d.txt")); }
static void watch_do_folder_gone(void) { RemoveDirectoryW(watch_path(L"inner")); }
static void watch_do_nothing(void) {}

/* 盯着的时候做一件事，把报的都要完（250 毫秒没有就算完） */
static void watch_case(const char *id, DWORD filter, BOOL subtree, watch_act act)
{
    HANDLE h = watch_open(FILE_LIST_DIRECTORY, FILE_FLAG_OVERLAPPED); OVERLAPPED o = {0}; DWORD got = 0; static DWORD buffer[2048]; char last[300] = ""; int round = 0; BOOL ok;
    o.hEvent = CreateEventW(NULL, TRUE, FALSE, NULL);
    printf("Window/watch_%s\t", id);
    ok = ReadDirectoryChangesW(h, buffer, sizeof(buffer), subtree, filter, NULL, &o, NULL); printf("ok=%d", ok);
    act();
    while (ok && round++ < 20 && WaitForSingleObject(o.hEvent, 250) == WAIT_OBJECT_0) {
        if (!GetOverlappedResult(h, &o, &got, FALSE)) { printf(" err=%lu", GetLastError()); break; }
        watch_print((char *)buffer, got, last, sizeof(last));
        ok = ReadDirectoryChangesW(h, buffer, sizeof(buffer), subtree, filter, NULL, &o, NULL);
    }
    printf("\n"); CancelIo(h); WaitForSingleObject(o.hEvent, 500); CloseHandle(h); CloseHandle(o.hEvent);
}

static DWORD WINAPI watch_later(void *unused) { (void)unused; Sleep(400); watch_write(L"eight.txt", 0); return 0; }

static void probe_watch(void)
{
    HANDLE h, e, port; WATCH_IOSB io; LONG s; static DWORD buffer[1024]; DWORD got, w; OVERLAPPED o = {0}, *po; ULONG_PTR key; BOOL ok; char last[300] = ""; int i;
    watch_notify = (watch_fn)(void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtNotifyChangeDirectoryFile");
    GetTempPathW(MAX_PATH - 40, watch_root); { WCHAR name[40]; wsprintfW(name, L"keainie-watch-%lu", GetCurrentProcessId()); lstrcatW(watch_root, name); }
    CreateDirectoryW(watch_root, NULL); Sleep(300);
    watch_case("nothing", WATCH_ALL, FALSE, watch_do_nothing);
    watch_case("create", WATCH_ALL, FALSE, watch_do_create);
    watch_case("create_full", WATCH_ALL, FALSE, watch_do_create_full);
    watch_case("write", WATCH_ALL, FALSE, watch_do_write);
    watch_case("write_names_only", FILE_NOTIFY_CHANGE_FILE_NAME, FALSE, watch_do_write);
    watch_case("write_size_only", FILE_NOTIFY_CHANGE_SIZE, FALSE, watch_do_write);
    watch_case("rename", WATCH_ALL, FALSE, watch_do_rename);
    watch_case("replace", WATCH_ALL, FALSE, watch_do_replace);
    watch_case("delete", WATCH_ALL, FALSE, watch_do_delete);
    watch_case("folder_files_only", FILE_NOTIFY_CHANGE_FILE_NAME, FALSE, watch_do_folder);
    watch_case("folder_gone", WATCH_ALL, FALSE, watch_do_folder_gone);
    watch_case("folder", WATCH_ALL, FALSE, watch_do_folder);
    watch_case("inside", WATCH_ALL, FALSE, watch_do_inside);
    watch_case("move_in", WATCH_ALL, FALSE, watch_do_move_in);
    watch_case("move_out", FILE_NOTIFY_CHANGE_FILE_NAME, FALSE, watch_do_move_out);
    watch_case("move_in_tree", FILE_NOTIFY_CHANGE_FILE_NAME, TRUE, watch_do_clean);
    watch_case("inside_tree", WATCH_ALL, TRUE, watch_do_inside);
    watch_case("move_tree", FILE_NOTIFY_CHANGE_FILE_NAME, TRUE, watch_do_move_in);
    watch_case("move_out_tree", FILE_NOTIFY_CHANGE_FILE_NAME, TRUE, watch_do_move_out);
    watch_case("attributes_tree", FILE_NOTIFY_CHANGE_ATTRIBUTES, TRUE, watch_do_attributes);
    watch_do_clean(); Sleep(100);

    /* 一开始答什么、IO_STATUS_BLOCK 动不动、事件清不清；变了以后写什么；没人要的时候变的，下一回要就有 */
    h = watch_open(FILE_LIST_DIRECTORY | SYNCHRONIZE, FILE_FLAG_OVERLAPPED); e = CreateEventW(NULL, TRUE, TRUE, NULL);
    memset(&io, 0x55, sizeof(io)); s = watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), WATCH_ALL, FALSE);
    printf("Window/watch_pending\t%08lX event=%lu io=%08lX", (unsigned long)s, WaitForSingleObject(e, 0), (unsigned long)io.u.Status);
    watch_write(L"one.txt", 0); w = WaitForSingleObject(e, 1000);
    printf(" then=%lu io=%08lX bytes=%lu action=%lu name=%lu next=%lu file=%lu\n", w, (unsigned long)io.u.Status, (unsigned long)io.Information, buffer[1], buffer[2], buffer[0], WaitForSingleObject(h, 0));
    watch_write(L"two.txt", 0); CreateDirectoryW(watch_path(L"three"), NULL); DeleteFileW(watch_path(L"two.txt")); Sleep(100);
    memset(&io, 0x55, sizeof(io)); s = watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), WATCH_ALL, FALSE); w = WaitForSingleObject(e, 1000);
    printf("Window/watch_between\t%08lX wait=%lu io=%08lX next_offset=%lu", (unsigned long)s, w, (unsigned long)io.u.Status, io.Information ? buffer[0] : 0); if (!w) watch_print((char *)buffer, io.Information, last, sizeof(last)); printf("\n");
    /* 第二回换了条件不算（文档：句柄头一回给的一直用） */
    ResetEvent(e); s = watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), FILE_NOTIFY_CHANGE_SECURITY, FALSE); watch_write(L"one.txt", 4); w = WaitForSingleObject(e, 500);
    printf("Window/watch_other_filter\t%08lX wait=%lu\n", (unsigned long)s, w);
    /* 取消 */
    if (w == 0) watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), WATCH_ALL, FALSE);
    while (WaitForSingleObject(e, 200) == 0) watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), WATCH_ALL, FALSE);
    io.u.Status = 0x55; SetLastError(0); ok = CancelIo(h); w = WaitForSingleObject(e, 1000);
    printf("Window/watch_cancel\tok=%d wait=%lu io=%08lX bytes=%lu\n", ok, w, (unsigned long)io.u.Status, (unsigned long)io.Information);
    /* 关掉 */
    ResetEvent(e); io.u.Status = 0x55; s = watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), WATCH_ALL, FALSE); CloseHandle(h); w = WaitForSingleObject(e, 1000);
    printf("Window/watch_close\t%08lX wait=%lu io=%08lX bytes=%lu\n", (unsigned long)s, w, (unsigned long)io.u.Status, (unsigned long)io.Information);
    /* 地方不够、不给地方 */
    for (i = 0; i < 3; i++) {
        static const ULONG sizes[] = {16, 0, 0}; h = watch_open(FILE_LIST_DIRECTORY, FILE_FLAG_OVERLAPPED); ResetEvent(e); memset(&io, 0x55, sizeof(io));
        s = watch_notify(h, e, NULL, NULL, &io, i == 2 ? NULL : buffer, sizes[i], WATCH_ALL, FALSE); watch_write(L"small.txt", 0); w = WaitForSingleObject(e, 500);
        printf("Window/watch_room_%d\t%08lX wait=%lu io=%08lX bytes=%lu", i, (unsigned long)s, w, (unsigned long)io.u.Status, (unsigned long)io.Information);
        ResetEvent(e); s = watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), WATCH_ALL, FALSE); w = WaitForSingleObject(e, 200);
        printf(" again=%08lX wait=%lu\n", (unsigned long)s, w); CloseHandle(h); DeleteFileW(watch_path(L"small.txt"));
    }
    /* 不对的 */
    h = watch_open(FILE_READ_ATTRIBUTES | SYNCHRONIZE, FILE_FLAG_OVERLAPPED); s = watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), WATCH_ALL, FALSE); printf("Window/watch_no_access\t%08lX\n", (unsigned long)s); CloseHandle(h);
    h = CreateFileW(watch_path(L"one.txt"), GENERIC_READ, 7, NULL, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, NULL); s = watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), WATCH_ALL, FALSE); printf("Window/watch_file\t%08lX\n", (unsigned long)s); CloseHandle(h);
    h = watch_open(FILE_LIST_DIRECTORY, FILE_FLAG_OVERLAPPED);
    s = watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), 0, FALSE); printf("Window/watch_no_filter\t%08lX", (unsigned long)s);
    s = watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), 0x1000, FALSE); printf(" beyond=%08lX", (unsigned long)s);
    s = watch_notify(e, e, NULL, NULL, &io, buffer, sizeof(buffer), WATCH_ALL, FALSE); printf(" event=%08lX", (unsigned long)s);
    s = watch_notify(h, h, NULL, NULL, &io, buffer, sizeof(buffer), WATCH_ALL, FALSE); printf(" file_as_event=%08lX\n", (unsigned long)s); CloseHandle(h);
    /* 等文件夹的句柄（FindFirstChangeNotification 就是这样） */
    h = FindFirstChangeNotificationW(watch_root, FALSE, FILE_NOTIFY_CHANGE_FILE_NAME); printf("Window/watch_find\tok=%d before=%lu", h != INVALID_HANDLE_VALUE, WaitForSingleObject(h, 100));
    watch_write(L"four.txt", 0); printf(" after=%lu", WaitForSingleObject(h, 1000)); printf(" still=%lu", WaitForSingleObject(h, 0));
    ok = FindNextChangeNotification(h); printf(" next=%d wait=%lu", ok, WaitForSingleObject(h, 200));
    DeleteFileW(watch_path(L"four.txt")); printf(" deleted=%lu", WaitForSingleObject(h, 1000)); watch_write(L"five.txt", 0); Sleep(100);
    ok = FindNextChangeNotification(h); printf(" missed=%d wait=%lu", ok, WaitForSingleObject(h, 300)); ok = FindCloseChangeNotification(h); printf(" close=%d\n", ok);
    h = FindFirstChangeNotificationW(watch_path(L"no-such"), FALSE, FILE_NOTIFY_CHANGE_FILE_NAME); printf("Window/watch_find_missing\tok=%d err=%lu\n", h != INVALID_HANDLE_VALUE, GetLastError());
    /* 完成端口 */
    h = watch_open(FILE_LIST_DIRECTORY, FILE_FLAG_OVERLAPPED); port = CreateIoCompletionPort(h, NULL, 77, 0); po = NULL; got = 0; key = 0;
    ok = ReadDirectoryChangesW(h, buffer, sizeof(buffer), FALSE, WATCH_ALL, NULL, &o, NULL); watch_write(L"six.txt", 0); w = GetQueuedCompletionStatus(port, &got, &key, &po, 1000);
    printf("Window/watch_port\tok=%d got=%lu key=%lu mine=%d some=%d", ok, w, (unsigned long)key, po == &o, got > 0);
    while (GetQueuedCompletionStatus(port, &got, &key, &po, 100)) {}
    printf("\n"); CloseHandle(h); CloseHandle(port);
    /* 同步打开的：等到变了才回来 */
    { HANDLE t = CreateThread(NULL, 0, watch_later, NULL, 0, NULL); h = watch_open(FILE_LIST_DIRECTORY, 0); ResetEvent(e); memset(&io, 0x55, sizeof(io)); w = GetTickCount();
      s = watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), WATCH_ALL, FALSE); w = GetTickCount() - w;
      printf("Window/watch_sync\t%08lX waited=%d", (unsigned long)s, w > 100); printf(" event=%lu io=%08lX\n", WaitForSingleObject(e, 1500), (unsigned long)io.u.Status);
      WaitForSingleObject(t, 2000); CloseHandle(t); CloseHandle(h); }
    /* 盯着的文件夹自己没了 */
    { static const WCHAR *names[] = {L"one.txt", L"two.txt", L"small.txt", L"four.txt", L"five.txt", L"six.txt", L"seven.txt", L"eight.txt", L"a.txt", L"b.txt", L"c.txt", L"full.txt", L"inner\\c.txt", L"inner\\d.txt"};
      for (i = 0; i < (int)(sizeof(names) / sizeof(names[0])); i++) DeleteFileW(watch_path(names[i])); RemoveDirectoryW(watch_path(L"three")); RemoveDirectoryW(watch_path(L"inner")); Sleep(100); }
    h = watch_open(FILE_LIST_DIRECTORY, FILE_FLAG_OVERLAPPED); ResetEvent(e); memset(&io, 0x55, sizeof(io)); s = watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), WATCH_ALL, FALSE);
    ok = RemoveDirectoryW(watch_root); w = WaitForSingleObject(e, 1000); printf("Window/watch_root_gone\t%08lX removed=%d wait=%lu io=%08lX bytes=%lu", (unsigned long)s, ok, w, (unsigned long)io.u.Status, (unsigned long)io.Information);
    s = watch_notify(h, e, NULL, NULL, &io, buffer, sizeof(buffer), WATCH_ALL, FALSE); printf(" again=%08lX\n", (unsigned long)s); CloseHandle(h);
    RemoveDirectoryW(watch_root); CloseHandle(e);
}
