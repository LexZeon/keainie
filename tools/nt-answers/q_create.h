/* SPDX-License-Identifier: MIT
 * 建文件、打开文件（NtCreateFile，ADR 0168）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 要跑它的人给：pNtCreateFile、pNtClose；准备动作 set_file、file_text、test_path；名字的拼法借 q_attributes.h 的 attr_path。
 * 名字都接在测试文件的名字后面（w.txt.a 这样）：底座的测试文件夹几次运行共用，测试文件的名字每次不一样，旧的不会挡着新的。
 * 原来整卷里的 15 道接的是 a.txt，问法一样：要 SYNCHRONIZE、同步、三种共享都给。
 * 文档「NtCreateFile」：CreateDisposition（FILE_SUPERSEDE 0、FILE_OPEN 1、FILE_CREATE 2、FILE_OPEN_IF 3、FILE_OVERWRITE 4、
 * FILE_OVERWRITE_IF 5），成功时 IO_STATUS_BLOCK 的 Information（FILE_SUPERSEDED 0、FILE_OPENED 1、FILE_CREATED 2、FILE_OVERWRITTEN 3），
 * 选项 FILE_DIRECTORY_FILE 1、FILE_SYNCHRONOUS_IO_NONALERT 0x20、FILE_NON_DIRECTORY_FILE 0x40、FILE_DELETE_ON_CLOSE 0x1000。 */

#define NC_SUPERSEDE 0
#define NC_OPEN 1
#define NC_NEW 2
#define NC_OPEN_IF 3
#define NC_OVERWRITE 4
#define NC_OVERWRITE_IF 5
#define NC_DIR 0x1
#define NC_SYNC 0x20
#define NC_NON_DIR 0x40
#define NC_DELETE_ON_CLOSE 0x1000
#define NC_HANDLE_UNTOUCHED ((HANDLE)(ULONG_PTR)0xa5a5a5a5)

static NTS create_call(OATTR *o, ACCESS_MASK access, ULONG disp, ULONG opts, HANDLE *h, IOSB *io)
{
    return pNtCreateFile(h, access | SYNCHRONIZE, o, io, NULL, 0, 7, disp, opts | NC_SYNC, NULL, 0);
}

/* 原来的问法：成功时打 Information，关上；失败时只打状态 */
static void create_ask(const char *id, OATTR *o, ACCESS_MASK access, ULONG disp, ULONG opts)
{
    HANDLE h = NULL; IOSB io; NTS s;
    IOSB_UNTOUCHED(io);
    s = create_call(o, access, disp, opts, &h, &io);
    if (s) { st(id, s); return; }
    SAY(id, "%08lX info=%llx", CODE(s), HEX(io.Information));
    pNtClose(h);
}

/* 问得细一点：成功时打 IOSB、句柄是不是 4 的倍数；失败时打句柄和 IOSB 动没动 */
static void create_full(const char *id, OATTR *o, ACCESS_MASK access, ULONG disp, ULONG opts)
{
    HANDLE h = NC_HANDLE_UNTOUCHED; IOSB io; NTS s;
    IOSB_UNTOUCHED(io);
    s = create_call(o, access, disp, opts, &h, &io);
    if (s) {
        SAY(id, "%08lX handle=%s iosb_untouched=%d", CODE(s), h == NC_HANDLE_UNTOUCHED ? "untouched" : h ? "other" : "zero",
            io.Information == 0x5a5a);
        return;
    }
    SAY(id, "%08lX iosb=%08lX info=%llx handle_ok=%d", CODE(s), CODE(io.u.Status), HEX(io.Information),
        h != NC_HANDLE_UNTOUCHED && h && !((ULONG_PTR)h & 3));
    pNtClose(h);
}

/* 测试文件先写成 abc，照 disp 打开、关上，再看里面还剩什么 */
static void create_contents(const char *id, ACCESS_MASK access, ULONG disp)
{
    struct attr_name n; HANDLE h = NULL; IOSB io; NTS s;
    set_file("abc");
    s = create_call(attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), access, disp, NC_NON_DIR, &h, &io);
    if (s) { st(id, s); return; }
    pNtClose(h);
    SAY(id, "%08lX info=%llx text=%s", CODE(s), HEX(io.Information), file_text());
}

/* 带着 FILE_DELETE_ON_CLOSE 打开、关上，再照原样打开一次：还在不在 */
static void create_delete(const char *id, OATTR *o, ACCESS_MASK access, ULONG opts)
{
    HANDLE h = NULL; IOSB io; NTS s, then; ULONG_PTR info;
    s = create_call(o, access, NC_OPEN, opts | NC_DELETE_ON_CLOSE, &h, &io);
    if (s) { SAY(id, "open=%08lX", CODE(s)); return; }
    info = io.Information;
    pNtClose(h);
    then = create_call(o, GENERIC_READ, NC_OPEN, opts & (NC_DIR | NC_NON_DIR), &h, &io);
    if (!then) pNtClose(h);
    SAY(id, "open=00000000 info=%llx then=%08lX", HEX(info), CODE(then));
}

/* 不算题：没有就建一个空文件 */
static void create_make(const char *leaf)
{
    struct attr_name n; HANDLE h = NULL; IOSB io;
    if (!create_call(attr_path(&n, 1, leaf, OBJ_CASE_INSENSITIVE), GENERIC_WRITE, NC_OPEN_IF, NC_NON_DIR, &h, &io)) pNtClose(h);
}

/* 不算题：删掉这一批建的东西 */
static void create_remove(const char *leaf, ULONG opts)
{
    struct attr_name n; HANDLE h = NULL; IOSB io;
    if (!create_call(attr_path(&n, 1, leaf, OBJ_CASE_INSENSITIVE), DELETE, NC_OPEN, opts | NC_DELETE_ON_CLOSE, &h, &io))
        pNtClose(h);
}

static void q_create(void)
{
    struct attr_name n;
#define NAME(leaf) attr_path(&n, 1, leaf, OBJ_CASE_INSENSITIVE)

    /* 原来的 15 道 */
    create_ask("NtCreateFile/open_missing", NAME(".a"), GENERIC_READ, NC_OPEN, 0);
    create_ask("NtCreateFile/create", NAME(".a"), GENERIC_WRITE, NC_NEW, 0);
    create_ask("NtCreateFile/create_again", NAME(".a"), GENERIC_WRITE, NC_NEW, 0);
    create_ask("NtCreateFile/open_other_case", NAME(".A"), GENERIC_READ, NC_OPEN, 0);
    create_ask("NtCreateFile/open_if", NAME(".a"), GENERIC_READ, NC_OPEN_IF, 0);
    create_ask("NtCreateFile/overwrite", NAME(".a"), GENERIC_WRITE, NC_OVERWRITE, 0);
    create_ask("NtCreateFile/supersede", NAME(".a"), GENERIC_WRITE | DELETE, NC_SUPERSEDE, 0);
    create_ask("NtCreateFile/missing_folder", NAME(".none\\a"), GENERIC_WRITE, NC_NEW, 0);
    create_ask("NtCreateFile/file_as_folder", NAME(".a\\b"), GENERIC_READ, NC_OPEN, 0);
    create_ask("NtCreateFile/open_file_as_directory", NAME(".a"), GENERIC_READ, NC_OPEN, NC_DIR);
    create_ask("NtCreateFile/open_directory_as_file", attr_path(&n, 0, "", OBJ_CASE_INSENSITIVE), GENERIC_READ, NC_OPEN, NC_NON_DIR);
    create_ask("NtCreateFile/star_in_name", NAME(".a*"), GENERIC_WRITE, NC_NEW, 0);
    create_ask("NtCreateFile/forward_slash", NAME("/a"), GENERIC_READ, NC_OPEN, 0);
    create_ask("NtCreateFile/empty_component", attr_path(&n, 0, "\\\\a", OBJ_CASE_INSENSITIVE), GENERIC_READ, NC_OPEN, 0);
    create_ask("NtCreateFile/bad_disposition", NAME(".a"), GENERIC_READ, 6, 0);

    /* 第二十批：没有的时候各种 disposition 怎么答，成功、失败时句柄和 IOSB */
    create_full("NtCreateFile/full_open", NAME(".a"), GENERIC_READ, NC_OPEN, 0);
    create_full("NtCreateFile/full_create_existing", NAME(".a"), GENERIC_WRITE, NC_NEW, 0);
    create_full("NtCreateFile/full_open_missing", NAME(".b"), GENERIC_READ, NC_OPEN, 0);
    create_ask("NtCreateFile/open_if_missing", NAME(".b"), GENERIC_READ, NC_OPEN_IF, 0);
    create_ask("NtCreateFile/overwrite_missing", NAME(".c"), GENERIC_WRITE, NC_OVERWRITE, 0);
    create_ask("NtCreateFile/overwrite_if_missing", NAME(".c"), GENERIC_WRITE, NC_OVERWRITE_IF, 0);
    create_ask("NtCreateFile/overwrite_if_existing", NAME(".c"), GENERIC_WRITE, NC_OVERWRITE_IF, 0);
    create_ask("NtCreateFile/supersede_missing", NAME(".d"), GENERIC_WRITE | DELETE, NC_SUPERSEDE, 0);
    create_ask("NtCreateFile/both_kinds", NAME(".a"), GENERIC_READ, NC_OPEN, NC_DIR | NC_NON_DIR);

    /* 打开以后里面还剩什么 */
    create_contents("NtCreateFile/open_if_keeps", GENERIC_READ, NC_OPEN_IF);
    create_contents("NtCreateFile/overwrite_empties", GENERIC_WRITE, NC_OVERWRITE);
    create_contents("NtCreateFile/overwrite_if_empties", GENERIC_WRITE, NC_OVERWRITE_IF);
    create_contents("NtCreateFile/supersede_empties", GENERIC_WRITE | DELETE, NC_SUPERSEDE);

    /* 文件夹 */
    create_ask("NtCreateFile/create_folder", NAME(".f"), FILE_LIST_DIRECTORY, NC_NEW, NC_DIR);
    create_ask("NtCreateFile/create_folder_again", NAME(".f"), FILE_LIST_DIRECTORY, NC_NEW, NC_DIR);
    create_ask("NtCreateFile/created_folder_as_file", NAME(".f"), GENERIC_READ, NC_OPEN, NC_NON_DIR);
    create_ask("NtCreateFile/open_if_folder", NAME(".f"), FILE_LIST_DIRECTORY, NC_OPEN_IF, NC_DIR);
    create_ask("NtCreateFile/open_if_new_folder", NAME(".g"), FILE_LIST_DIRECTORY, NC_OPEN_IF, NC_DIR);
    create_ask("NtCreateFile/create_in_new_folder", NAME(".f\\x"), GENERIC_WRITE, NC_NEW, 0);
    create_ask("NtCreateFile/overwrite_folder", NAME(".f"), GENERIC_WRITE, NC_OVERWRITE, NC_DIR);
    create_ask("NtCreateFile/supersede_folder", NAME(".f"), GENERIC_WRITE | DELETE, NC_SUPERSEDE, NC_DIR);
    create_ask("NtCreateFile/overwrite_existing_folder", NAME(".f"), GENERIC_WRITE, NC_OVERWRITE, 0);
    create_ask("NtCreateFile/create_file_over_folder", NAME(".f"), GENERIC_WRITE, NC_NEW, 0);
    create_ask("NtCreateFile/create_folder_over_file", NAME(".a"), FILE_LIST_DIRECTORY, NC_NEW, NC_DIR);
    /* 已有的空文件夹：清空、换新的 */
    create_ask("NtCreateFile/overwrite_if_existing_folder", NAME(".g"), GENERIC_WRITE, NC_OVERWRITE_IF, 0);
    create_ask("NtCreateFile/supersede_existing_folder", NAME(".g"), GENERIC_WRITE | DELETE, NC_SUPERSEDE, 0);

    /* 关上时删掉 */
    create_delete("NtCreateFile/delete_on_close_without_delete", NAME(".b"), GENERIC_READ, NC_NON_DIR);
    create_make(".b");
    create_delete("NtCreateFile/delete_on_close", NAME(".b"), DELETE, NC_NON_DIR);
    create_delete("NtCreateFile/delete_on_close_folder_not_empty", NAME(".f"), DELETE, NC_DIR);
    create_delete("NtCreateFile/delete_on_close_file_in_folder", NAME(".f\\x"), DELETE, NC_NON_DIR);
    create_delete("NtCreateFile/delete_on_close_folder", NAME(".f"), DELETE, NC_DIR);

    create_remove(".a", NC_NON_DIR);
    create_remove(".c", NC_NON_DIR);
    create_remove(".d", NC_NON_DIR);
    create_remove(".g", NC_DIR);
#undef NAME
}
