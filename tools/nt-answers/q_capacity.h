/* SPDX-License-Identifier: MIT
 * 查卷容量（第 3、7 类）。整卷，放在 q_fileinfo.h、q_volume.h 后。
 * 依据 Microsoft Learn「NtQueryVolumeInformationFile」「FILE_FS_SIZE_INFORMATION」
 * 「FILE_FS_FULL_SIZE_INFORMATION」「GetDiskFreeSpaceW」「GetDiskFreeSpaceExW」。
 * 只比较关系。两次查询之间剩余量会变，不比跨样本剩余量，不打印路径、总量或余量。
 */
struct cap_result {
    LONGLONG total, caller, actual;
    ULONG sectors, bytes;
    int complete;
};

/* 用 8 字节对齐的实存放返回值，按类读公开字段。短、长、正好三种长度都留哨兵。 */
static struct cap_result cap_query(const char *id, HANDLE h, int cls, ULONG len)
{
    struct cap_result r = {0};
    DECLSPEC_ALIGN(8) BYTE buf[48];
    BYTE untouched[sizeof(buf)];
    IOSB io;
    NTS s;
    ULONG need = cls == 3 ? 24 : 32;
    int order = -1, unit = -1;
    if (!h) { SAY(id, "setup_failed"); return r; }
    memset(buf, 0xa5, sizeof(buf));
    memset(untouched, 0xa5, sizeof(untouched));
    IOSB_UNTOUCHED(io);
    s = pNtQueryVolumeInformationFile(h, &io, buf, len, cls);
    if (!s && len >= need && io.Information >= need && io.Information <= len) {
        memcpy(&r.total, buf, 8);
        memcpy(&r.caller, buf + 8, 8);
        if (cls == 7) memcpy(&r.actual, buf + 16, 8);
        memcpy(&r.sectors, buf + need - 8, 4);
        memcpy(&r.bytes, buf + need - 4, 4);
        r.complete = 1;
        order = r.total > 0 && r.caller >= 0 && r.caller <= r.total
                && (cls == 3 || r.caller <= r.actual);
        unit = r.sectors != 0 && r.bytes != 0;
    }
    SAY(id, "%08lX io=%08lX info=%llx untouched=%d tail=%d bound=%d unit=%d",
        CODE(s), CODE(io.u.Status), HEX(io.Information),
        !memcmp(buf, untouched, sizeof(buf)),
        !memcmp(buf + need, untouched + need, sizeof(buf) - need), order, unit);
    return r;
}

static void cap_compare(struct cap_result a, struct cap_result b)
{
    WCHAR root[MAX_PATH * 3];
    DWORD sectors, bytes, spare, count;
    ULARGE_INTEGER avail, total, actual;
    int complete = a.complete && b.complete;
    int path = !!GetVolumePathNameW(dir, root, MAX_PATH * 3);
    int basic = path && GetDiskFreeSpaceW(root, &sectors, &bytes, &spare, &count);
    int ex = !!GetDiskFreeSpaceExW(dir, &avail, &total, &actual);
    ULONGLONG cluster = HEX(b.sectors) * b.bytes;
    int can_compare = ex && b.complete && cluster != 0;
    SAY("NtQueryVolumeInformationFile/cap_classes", "total=%d sectors=%d bytes=%d",
        complete ? a.total == b.total : -1, complete ? a.sectors == b.sectors : -1,
        complete ? a.bytes == b.bytes : -1);
    SAY("NtQueryVolumeInformationFile/cap_geometry", "root=%d basic=%d sectors=%d bytes=%d",
        path, basic, basic && b.complete ? b.sectors == sectors : -1,
        basic && b.complete ? b.bytes == bytes : -1);
    SAY("NtQueryVolumeInformationFile/cap_bytes", "ex=%d total=%d aligned=%d bound=%d",
        ex, can_compare ? b.total >= 0 && total.QuadPart / cluster == HEX(b.total) : -1,
        can_compare ? !(total.QuadPart % cluster) && !(avail.QuadPart % cluster)
                        && !(actual.QuadPart % cluster) : -1,
        ex ? avail.QuadPart <= total.QuadPart && avail.QuadPart <= actual.QuadPart : -1);
}

static void q_capacity(void)
{
    const WCHAR *leaf = L"\\cap281.dat";
    struct fi_name n;
    struct cap_result a, b;
    IOSB io;
    HANDLE file = NULL, sync, folder;
    NTS s = pNtCreateFile(&file, FILE_READ_ATTRIBUTES | SYNCHRONIZE, fi_path(&n, leaf),
                          &io, NULL, 0, 7, FILE_CREATE_, FILE_NON_DIRECTORY | FILE_SYNC, NULL, 0);
    if (s || !file) { SAY("NtQueryVolumeInformationFile/cap_setup", "%08lX", CODE(s)); return; }

    a = cap_query("NtQueryVolumeInformationFile/cap3_exact", file, 3, 24);
    b = cap_query("NtQueryVolumeInformationFile/cap7_exact", file, 7, 32);
    cap_compare(a, b);
    cap_query("NtQueryVolumeInformationFile/cap3_short", file, 3, 23);
    cap_query("NtQueryVolumeInformationFile/cap7_short", file, 7, 31);
    cap_query("NtQueryVolumeInformationFile/cap3_long", file, 3, 40);
    cap_query("NtQueryVolumeInformationFile/cap7_long", file, 7, 40);
    sync = fi_open(leaf, SYNCHRONIZE, FILE_NON_DIRECTORY);
    cap_query("NtQueryVolumeInformationFile/cap3_sync", sync, 3, 24);
    cap_query("NtQueryVolumeInformationFile/cap7_sync", sync, 7, 32);
    if (sync) pNtClose(sync);
    folder = fi_open(L"", FILE_LIST_DIRECTORY, FILE_DIRECTORY);
    cap_query("NtQueryVolumeInformationFile/cap3_folder", folder, 3, 24);
    cap_query("NtQueryVolumeInformationFile/cap7_folder", folder, 7, 32);
    if (folder) pNtClose(folder);
    s = pNtClose(file);
    if (s) { SAY("NtQueryVolumeInformationFile/cap_close", "%08lX", CODE(s)); }
    else {
        cap_query("NtQueryVolumeInformationFile/cap3_closed", file, 3, 24);
        cap_query("NtQueryVolumeInformationFile/cap7_closed", file, 7, 32);
        cap_query("NtQueryVolumeInformationFile/cap3_closed_short", file, 3, 23);
        cap_query("NtQueryVolumeInformationFile/cap7_closed_short", file, 7, 31);
    }
    fi_remove(leaf);
}
