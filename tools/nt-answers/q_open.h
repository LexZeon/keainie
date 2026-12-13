/* SPDX-License-Identifier: MIT
 * 打开已有的文件（NtOpenFile，ADR 0158）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 要跑它的人给：pNtOpenFile、pNtWriteFile、pNtClose、pNtQueryAttributesFile、pNtQueryVolumeInformationFile；
 * 准备动作 set_file、test_path；名字的拼法借 q_attributes.h 的 attr_path、attr_text，查设备借 q_volume.h 的 volume_device。
 * 文档「NtOpenFile」「NtCreateFile」（选项 FILE_DIRECTORY_FILE 1、FILE_SYNCHRONOUS_IO_NONALERT 0x20、FILE_NON_DIRECTORY_FILE 0x40，
 * 成功时 IO_STATUS_BLOCK 的 Information 是 FILE_OPENED 1）、「File Access Rights Constants」「File Security and Access Rights」。
 * 共享（两个人同时打开）这一批不问，下一批问。 */

#define OPEN_DIR 0x1
#define OPEN_SYNC 0x20
#define OPEN_NON_DIR 0x40
#define OPEN_LIST 0x1 /* FILE_LIST_DIRECTORY */
#define OPEN_HANDLE_UNTOUCHED ((HANDLE)(ULONG_PTR)0xa5a5a5a5)

/* 打开一次：成功时打 IOSB、句柄是不是 4 的倍数，再关上；失败时打句柄和 IOSB 动没动 */
static void open_ask(const char *id, OATTR *o, ACCESS_MASK access, ULONG share, ULONG options)
{
    HANDLE h = OPEN_HANDLE_UNTOUCHED; IOSB io; NTS s;
    IOSB_UNTOUCHED(io);
    s = pNtOpenFile(&h, access, o, &io, share, options);
    if (s) {
        SAY(id, "%08lX handle=%s iosb_untouched=%d", CODE(s), h == OPEN_HANDLE_UNTOUCHED ? "untouched" : h ? "other" : "zero",
            io.Information == 0x5a5a);
        return;
    }
    SAY(id, "%08lX iosb=%08lX info=%llx handle_ok=%d", CODE(s), CODE(io.u.Status), HEX(io.Information),
        h != OPEN_HANDLE_UNTOUCHED && h && !((ULONG_PTR)h & 3));
    pNtClose(h);
}

/* 打开以后在开头写 1 个字节：打开时要的权限够不够写 */
static void open_write(const char *id, OATTR *o, ACCESS_MASK access, ULONG options)
{
    HANDLE h = NULL; IOSB io; NTS s; LARGE_INTEGER at; char x[1] = { 'x' };
    s = pNtOpenFile(&h, access, o, &io, 7, options);
    if (s) { SAY(id, "open=%08lX", CODE(s)); return; }
    at.QuadPart = 0;
    s = pNtWriteFile(h, NULL, NULL, NULL, &io, x, 1, &at, NULL);
    SAY(id, "open=00000000 write=%08lX", CODE(s));
    pNtClose(h);
}

/* 打开以后问是哪类设备 */
static void open_device(const char *id, OATTR *o, ACCESS_MASK access, ULONG options)
{
    HANDLE h = NULL; IOSB io; NTS s = pNtOpenFile(&h, access, o, &io, 7, options);
    if (s) { SAY(id, "open=%08lX", CODE(s)); return; }
    volume_device(id, h);
    pNtClose(h);
}

static void q_open(void)
{
    struct attr_name n; HANDLE h; IOSB io; NTS s; OATTR *o; LONGLONG buf[6];

    set_file("abc"); /* 测试文件（host.h） */
    /* 原来的 5 道。整卷里原来打开的是 NtCreateFile 那几道题建的 a.txt，现在是测试文件，问法一样 */
    st("NtOpenFile/ok", s = pNtOpenFile(&h, GENERIC_READ | SYNCHRONIZE, attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), &io, 7, OPEN_SYNC));
    if (!s) pNtClose(h);
    st("NtOpenFile/missing", pNtOpenFile(&h, GENERIC_READ | SYNCHRONIZE, attr_path(&n, 0, "\\b.txt", OBJ_CASE_INSENSITIVE), &io, 7, OPEN_SYNC));
    st("NtOpenFile/relative_without_root", pNtOpenFile(&h, GENERIC_READ | SYNCHRONIZE, attr_text(&n, "a.txt"), &io, 7, OPEN_SYNC));
    {
        /* 没用到的盘符：从 Z 往下找根查不到的（原来用 GetLogicalDrives，单题那份不能调用 kernel32） */
        char root[] = "\\??\\Z:\\nothing";
        while (root[4] > 'D') {
            root[7] = 0;
            if (pNtQueryAttributesFile(attr_text(&n, root), buf)) break;
            root[4]--;
        }
        root[7] = 'n';
        o = attr_text(&n, root);
        st("NtOpenFile/missing_drive", pNtOpenFile(&h, GENERIC_READ | SYNCHRONIZE, o, &io, 7, OPEN_SYNC));
        o->Length = 4;
        st("NtOpenFile/bad_attributes_length", pNtOpenFile(&h, GENERIC_READ | SYNCHRONIZE, o, &io, 7, OPEN_SYNC));
    }

    /* 文件：IOSB 写什么、句柄长什么样；不要同步、一点权限都不要；找不到时动没动句柄和 IOSB */
    open_ask("NtOpenFile/file", attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), GENERIC_READ | SYNCHRONIZE, 7, OPEN_SYNC);
    open_ask("NtOpenFile/file_async", attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), GENERIC_READ, 7, 0);
    open_ask("NtOpenFile/no_access", attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), 0, 7, 0);
    open_ask("NtOpenFile/missing_leaves", attr_path(&n, 0, "\\b.txt", OBJ_CASE_INSENSITIVE), GENERIC_READ | SYNCHRONIZE, 7, OPEN_SYNC);

    /* 文件夹和文件：要文件夹、要文件、两个都要、不说 */
    open_ask("NtOpenFile/folder", attr_path(&n, 0, "", OBJ_CASE_INSENSITIVE), OPEN_LIST | SYNCHRONIZE, 7, OPEN_DIR | OPEN_SYNC);
    open_ask("NtOpenFile/folder_plain", attr_path(&n, 0, "", OBJ_CASE_INSENSITIVE), GENERIC_READ | SYNCHRONIZE, 7, OPEN_SYNC);
    open_ask("NtOpenFile/folder_as_file", attr_path(&n, 0, "", OBJ_CASE_INSENSITIVE), GENERIC_READ | SYNCHRONIZE, 7, OPEN_NON_DIR | OPEN_SYNC);
    open_ask("NtOpenFile/file_as_folder", attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), GENERIC_READ | SYNCHRONIZE, 7, OPEN_DIR | OPEN_SYNC);
    open_ask("NtOpenFile/both_kinds", attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), GENERIC_READ | SYNCHRONIZE, 7,
             OPEN_DIR | OPEN_NON_DIR | OPEN_SYNC);
    {
        const char *p = test_path(); char root[16]; int i;
        for (i = 0; i < 7 && p[i]; i++) root[i] = p[i]; /* \??\C:\ */
        root[i] = 0;
        open_ask("NtOpenFile/drive_root", attr_text(&n, root), OPEN_LIST | SYNCHRONIZE, 7, OPEN_DIR | OPEN_SYNC);
    }

    /* 参数不对：同步却没要 SYNCHRONIZE、不认识的选项、不认识的共享方式、句柄或 IOSB 放不了 */
    open_ask("NtOpenFile/sync_without_synchronize", attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), GENERIC_READ, 7, OPEN_SYNC);
    open_ask("NtOpenFile/bad_option", attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), GENERIC_READ | SYNCHRONIZE, 7, OPEN_SYNC | 0x1000000);
    open_ask("NtOpenFile/bad_share", attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), GENERIC_READ | SYNCHRONIZE, 8, OPEN_SYNC);
    st("NtOpenFile/null_handle", pNtOpenFile(NULL, GENERIC_READ | SYNCHRONIZE, attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), &io, 7, OPEN_SYNC));
    st("NtOpenFile/null_iosb", s = pNtOpenFile(&h, GENERIC_READ | SYNCHRONIZE, attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), NULL, 7, OPEN_SYNC));
    if (!s) pNtClose(h);

    /* 名字：别的大小写（给了和没给 OBJ_CASE_INSENSITIVE）、星号 */
    o = attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE);
    {
        int i = o->ObjectName->Length / 2;
        while (i && n.text[i - 1] != '\\') { i--; if (n.text[i] >= 'a' && n.text[i] <= 'z') n.text[i] -= 32; }
    }
    open_ask("NtOpenFile/other_case", o, GENERIC_READ | SYNCHRONIZE, 7, OPEN_SYNC);
    o->Attributes = 0;
    open_ask("NtOpenFile/other_case_sensitive", o, GENERIC_READ | SYNCHRONIZE, 7, OPEN_SYNC);
    open_ask("NtOpenFile/star", attr_path(&n, 0, "\\w*.txt", OBJ_CASE_INSENSITIVE), GENERIC_READ | SYNCHRONIZE, 7, OPEN_SYNC);

    /* 打开以后：是哪类设备（NUL、文件夹） */
    open_device("NtOpenFile/nul_device", attr_text(&n, "\\??\\NUL"), GENERIC_READ | GENERIC_WRITE | SYNCHRONIZE, OPEN_SYNC);
    open_device("NtOpenFile/folder_device", attr_path(&n, 0, "", OBJ_CASE_INSENSITIVE), OPEN_LIST | SYNCHRONIZE, OPEN_DIR | OPEN_SYNC);

    /* 打开以后写：只要了读、要了 GENERIC_WRITE、只要了 FILE_WRITE_DATA、文件夹 */
    open_write("NtOpenFile/write_read_only", attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), GENERIC_READ | SYNCHRONIZE, OPEN_SYNC);
    open_write("NtOpenFile/write_generic_write", attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), GENERIC_WRITE | SYNCHRONIZE, OPEN_SYNC);
    open_write("NtOpenFile/write_data_only", attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), FILE_WRITE_DATA | SYNCHRONIZE, OPEN_SYNC);
    open_write("NtOpenFile/write_folder", attr_path(&n, 0, "", OBJ_CASE_INSENSITIVE), GENERIC_WRITE | SYNCHRONIZE, OPEN_DIR | OPEN_SYNC);
    set_file("abc");
}
