/* SPDX-License-Identifier: MIT
 * 按名字查文件属性（NtQueryAttributesFile，ADR 0157）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 要跑它的人给：pNtQueryAttributesFile；准备动作 set_file、test_path（测试文件的 NT 路径，比如 \??\C:\…\w.txt）、file_time。
 * 文档「NtQueryAttributesFile」「FILE_BASIC_INFORMATION」（建立、访问、写、改动 4 个时间各 8 字节，再是 4 字节的属性）、
 * 「File Attribute Constants」「OBJECT_ATTRIBUTES structure」。时间每台机器不一样，只问是不是在合理的范围里、先后对不对。 */

#define ATTR_UNTOUCHED ((LONGLONG)0xa5a5a5a5a5a5a5a5ULL)
struct attr_name { USTR u; OATTR o; WCHAR text[600]; };

/* 测试文件所在的文件夹加上 leaf；whole 为真时是测试文件本身加上 leaf */
static OATTR *attr_path(struct attr_name *n, int whole, const char *leaf, ULONG flags)
{
    const char *p = test_path(), *cut = p; int i = 0;
    for (; p[i]; i++) if (p[i] == '\\') cut = p + i;
    if (whole) cut = p + i;
    for (i = 0; p + i < cut; i++) n->text[i] = (unsigned char)p[i];
    for (; *leaf; leaf++) n->text[i++] = (unsigned char)*leaf;
    n->text[i] = 0;
    n->u.Buffer = n->text; n->u.Length = (USHORT)(i * 2); n->u.MaximumLength = n->u.Length + 2;
    n->o.Length = sizeof(n->o); n->o.RootDirectory = NULL; n->o.ObjectName = &n->u; n->o.Attributes = flags;
    n->o.Sd = n->o.Qos = NULL; /* 不用 memset：单题那份不引任何库 */
    return &n->o;
}
/* 只换名字：从根写起的 */
static OATTR *attr_text(struct attr_name *n, const char *text)
{
    int i = 0;
    for (; text[i]; i++) n->text[i] = (unsigned char)text[i];
    n->text[i] = 0;
    n->u.Buffer = n->text; n->u.Length = (USHORT)(i * 2); n->u.MaximumLength = n->u.Length + 2;
    n->o.Length = sizeof(n->o); n->o.RootDirectory = NULL; n->o.ObjectName = &n->u; n->o.Attributes = OBJ_CASE_INSENSITIVE;
    n->o.Sd = n->o.Qos = NULL;
    return &n->o;
}

/* 问一次：成功时打属性、属性后面 4 个字节动没动、4 个时间合不合理；失败时打答案有没有动 */
static void attr_ask(const char *id, OATTR *o)
{
    LONGLONG buf[6], now = file_time(), year2020 = 132223104000000000LL; NTS s; int i, sane = 1;
    for (i = 0; i < 6; i++) buf[i] = ATTR_UNTOUCHED;
    s = pNtQueryAttributesFile(o, buf);
    if (s) { SAY(id, "%08lX untouched=%d", CODE(s), buf[0] == ATTR_UNTOUCHED && buf[4] == ATTR_UNTOUCHED); return; }
    for (i = 0; i < 4; i++) sane &= buf[i] > year2020 && buf[i] <= now + 36000000000LL;
    /* 属性在第 5 个 8 字节的低 4 个字节，高 4 个是后面补齐的 */
    SAY(id, "%08lX attributes=%lx after=%lx times_sane=%d created_before_written=%d written_before_changed=%d", CODE(s),
        (unsigned long)(buf[4] & 0xffffffff), (unsigned long)((unsigned long long)buf[4] >> 32), sane, buf[0] <= buf[2], buf[2] <= buf[3]);
}

static void q_attributes(void)
{
    struct attr_name n; LONGLONG buf[6];

    set_file("abc"); /* 测试文件（host.h） */
    st("NtQueryAttributesFile/ok", pNtQueryAttributesFile(attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), buf));
    st("NtQueryAttributesFile/missing", pNtQueryAttributesFile(attr_path(&n, 0, "\\b.txt", OBJ_CASE_INSENSITIVE), buf));
    st("NtQueryAttributesFile/relative_without_root", pNtQueryAttributesFile(attr_text(&n, "a.txt"), buf));

    /* 文件、文件夹：属性、时间、答案摆多长 */
    attr_ask("NtQueryAttributesFile/file", attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE));
    attr_ask("NtQueryAttributesFile/folder", attr_path(&n, 0, "", OBJ_CASE_INSENSITIVE));
    attr_ask("NtQueryAttributesFile/folder_trailing_backslash", attr_path(&n, 0, "\\", OBJ_CASE_INSENSITIVE));
    attr_ask("NtQueryAttributesFile/file_trailing_backslash", attr_path(&n, 1, "\\", OBJ_CASE_INSENSITIVE));

    /* 大小写：给了 OBJ_CASE_INSENSITIVE 和没给 */
    {
        OATTR *o = attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE); int i = o->ObjectName->Length / 2;
        while (i && n.text[i - 1] != '\\') { i--; if (n.text[i] >= 'a' && n.text[i] <= 'z') n.text[i] -= 32; }
        attr_ask("NtQueryAttributesFile/other_case", o);
        o->Attributes = 0;
        attr_ask("NtQueryAttributesFile/other_case_sensitive", o);
    }

    /* 路径的写法：找不到的文件夹、把文件当文件夹、正斜杠、点、两个点、星号、结尾的点、中间空的一段（多一个反斜杠） */
    attr_ask("NtQueryAttributesFile/missing_folder", attr_path(&n, 0, "\\none\\b.txt", OBJ_CASE_INSENSITIVE));
    attr_ask("NtQueryAttributesFile/file_as_folder", attr_path(&n, 1, "\\b", OBJ_CASE_INSENSITIVE));
    attr_ask("NtQueryAttributesFile/forward_slash", attr_path(&n, 0, "/", OBJ_CASE_INSENSITIVE));
    attr_ask("NtQueryAttributesFile/dot", attr_path(&n, 0, "\\.", OBJ_CASE_INSENSITIVE));
    attr_ask("NtQueryAttributesFile/dot_dot", attr_path(&n, 0, "\\..", OBJ_CASE_INSENSITIVE));
    attr_ask("NtQueryAttributesFile/star", attr_path(&n, 0, "\\w*.txt", OBJ_CASE_INSENSITIVE));
    attr_ask("NtQueryAttributesFile/trailing_dot", attr_path(&n, 1, ".", OBJ_CASE_INSENSITIVE));
    {
        OATTR *o = attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE); int i = o->ObjectName->Length / 2, j;
        while (i && n.text[i - 1] != '\\') i--;
        for (j = o->ObjectName->Length / 2; j >= i; j--) n.text[j + 1] = n.text[j]; /* 文件名前面多一个反斜杠 */
        n.text[i] = '\\'; o->ObjectName->Length += 2; o->ObjectName->MaximumLength += 2;
        attr_ask("NtQueryAttributesFile/double_backslash", o);
    }

    /* 盘的根、只有盘符、NUL 设备、空名字 */
    {
        const char *p = test_path(); char root[16]; int i;
        for (i = 0; i < 7 && p[i]; i++) root[i] = p[i]; /* \??\C:\ */
        root[i] = 0;
        attr_ask("NtQueryAttributesFile/drive_root", attr_text(&n, root));
        root[6] = 0;
        attr_ask("NtQueryAttributesFile/drive_only", attr_text(&n, root));
    }
    attr_ask("NtQueryAttributesFile/nul", attr_text(&n, "\\??\\NUL"));
    attr_ask("NtQueryAttributesFile/empty_name", attr_text(&n, ""));

    /* 参数：名字的指针是空的、OBJECT_ATTRIBUTES 的长度不对、放答案的地方是空的、OBJECT_ATTRIBUTES 是空的 */
    attr_text(&n, "x"); n.o.ObjectName = NULL;
    attr_ask("NtQueryAttributesFile/null_name", &n.o);
    attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE); n.o.Length = 4;
    attr_ask("NtQueryAttributesFile/bad_attributes_length", &n.o);
    st("NtQueryAttributesFile/null_buffer", pNtQueryAttributesFile(attr_path(&n, 1, "", OBJ_CASE_INSENSITIVE), NULL));
    st("NtQueryAttributesFile/null_attributes", pNtQueryAttributesFile(NULL, buf));
}
