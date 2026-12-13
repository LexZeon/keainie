/* SPDX-License-Identifier: MIT
 * 名字空间的题：NtOpenDirectoryObject、NtOpenSection。两边共用这一份（ADR 0147），准备动作见 host.h 的 named_*。
 * 依据：文档「ZwOpenDirectoryObject」「ZwOpenSection」；命名对象在会话的 BaseNamedObjects 里（文档「Kernel object namespaces」）。
 * 名字只用 ASCII，用到时拷成 WCHAR：底座的测试把题目编成 Mac 程序，那里 L"" 一个字是 4 个字节。 */
#ifndef OBJ_CASE_INSENSITIVE
#define OBJ_CASE_INSENSITIVE 0x40
#endif
#ifndef OBJ_OPENIF
#define OBJ_OPENIF 0x80 /* 建的时候名字已经有了就打开原来的（文档「InitializeObjectAttributes macro」） */
#endif

struct object_name { USTR u; WCHAR text[80]; };
static USTR *object_name(struct object_name *n, const char *s)
{
    USHORT i;
    for (i = 0; s[i] && i < 79; i++) n->text[i] = (WCHAR)(unsigned char)s[i];
    n->text[i] = 0;
    n->u.Buffer = n->text; n->u.Length = (USHORT)(i * 2); n->u.MaximumLength = (USHORT)(n->u.Length + 2);
    return &n->u;
}
static void names_attr(OATTR *o, HANDLE root, USTR *u)
{
    o->Length = sizeof(*o); o->RootDirectory = root; o->ObjectName = u; o->Attributes = OBJ_CASE_INSENSITIVE; o->Sd = NULL; o->Qos = NULL;
}

static void q_directory(void)
{
    HANDLE root = NULL, h; struct object_name n; OATTR o; NTS s;
#define DIR_TRY(id, access) do { h = NULL; s = pNtOpenDirectoryObject(&h, access, &o); st("NtOpenDirectoryObject/" id, s); if (!s) pNtClose(h); } while (0)
    names_attr(&o, NULL, object_name(&n, "\\"));
    DIR_TRY("root", 3);
    object_name(&n, "\\BaseNamedObjects"); DIR_TRY("base_named_objects", 3);
    object_name(&n, "\\basenamedOBJECTS"); DIR_TRY("other_case", 3);
    o.Attributes = 0; DIR_TRY("other_case_sensitive", 3); o.Attributes = OBJ_CASE_INSENSITIVE;
    object_name(&n, "\\BaseNamedObjects\\"); DIR_TRY("trailing_slash", 3);
    object_name(&n, "\\\\BaseNamedObjects"); DIR_TRY("double_slash", 3);
    object_name(&n, "\\KeainieMissing"); DIR_TRY("missing", 3);
    object_name(&n, "\\KeainieMissing\\x"); DIR_TRY("missing_parent", 3);
    object_name(&n, ""); DIR_TRY("empty_name", 3);
    object_name(&n, "BaseNamedObjects"); DIR_TRY("relative_without_root", 3);
    object_name(&n, "\\KnownDlls\\ntdll.dll"); DIR_TRY("not_a_directory", 3);
    object_name(&n, "\\"); if (!pNtOpenDirectoryObject(&root, 3, &o)) {
        names_attr(&o, root, &n.u);
        object_name(&n, "BaseNamedObjects"); DIR_TRY("relative", 3);
        object_name(&n, "\\BaseNamedObjects"); DIR_TRY("leading_slash_with_root", 3);
        object_name(&n, ""); DIR_TRY("empty_name_with_root", 3);
        names_attr(&o, root, NULL); DIR_TRY("null_name_with_root", 3);
        names_attr(&o, root, &n.u);
        pNtClose(root);
        object_name(&n, "BaseNamedObjects"); DIR_TRY("closed_root", 3);
    }
    /* 第二批（ADR 0147 列的「没问过」）：长度是单数、名字指针为空、前面找不到后面又空一段 */
    names_attr(&o, NULL, object_name(&n, "\\BaseNamedObjects")); n.u.Length += 1; DIR_TRY("odd_length", 3);
    names_attr(&o, NULL, NULL); DIR_TRY("null_name", 3);
    names_attr(&o, NULL, object_name(&n, "\\KeainieMissing\\\\x")); DIR_TRY("missing_then_empty", 3);
    names_attr(&o, NULL, object_name(&n, "\\")); o.Length = 1; DIR_TRY("bad_length", 3);
    h = NULL; st("NtOpenDirectoryObject/null_attributes", pNtOpenDirectoryObject(&h, 3, NULL));
}

static void q_open_section(void)
{
    HANDLE made, ev, root = NULL, h; struct object_name n; OATTR o; NTS s; void *p; SIZE_T size; LARGE_INTEGER big;
#define SEC_TRY(id, access) do { h = NULL; s = pNtOpenSection(&h, access, &o); st("NtOpenSection/" id, s); if (!s) pNtClose(h); } while (0)
/* 带名字建 4 KB 能读能写的 section；成功（含 40000000）时句柄留给调用的人关 */
#define CREATE_TRY(id, flags, bytes) do { h = NULL; big.QuadPart = (bytes); o.Attributes = (flags); \
    s = pNtCreateSection(&h, SECTION_ALL_ACCESS, &o, &big, PAGE_READWRITE, SEC_COMMIT, NULL); st("NtCreateSection/" id, s); } while (0)
    names_attr(&o, NULL, object_name(&n, "\\KnownDlls\\ntdll.dll")); SEC_TRY("known_dll", SECTION_MAP_READ | SECTION_MAP_EXECUTE);
    object_name(&n, "\\KnownDlls\\NTDLL.DLL"); SEC_TRY("known_dll_other_case", SECTION_MAP_READ);
    object_name(&n, "\\KnownDlls\\keainie-missing.dll"); SEC_TRY("known_dll_missing", SECTION_MAP_READ);
    object_name(&n, "\\KeainieMissing\\x"); SEC_TRY("missing_parent", SECTION_MAP_READ);
    object_name(&n, "\\KnownDlls"); SEC_TRY("is_a_directory", SECTION_MAP_READ);
    object_name(&n, ""); SEC_TRY("empty_name", SECTION_MAP_READ);
    h = NULL; st("NtOpenSection/null_attributes", pNtOpenSection(&h, SECTION_MAP_READ, NULL));

    /* 会话的 BaseNamedObjects（「Local\」开头的名字都在这里），先打开它，名字都相对它来问 */
    object_name(&n, named_objects()); s = pNtOpenDirectoryObject(&root, 3, &o); st("NtOpenDirectoryObject/session", s); if (s) return;
    made = named_section("KeainieAnswersSection");
    ev = named_event("KeainieAnswersEvent");
    names_attr(&o, root, &n.u);
    object_name(&n, "KeainieAnswersSection"); SEC_TRY("named", SECTION_ALL_ACCESS);
    object_name(&n, "keainieanswersSECTION"); SEC_TRY("named_other_case", SECTION_ALL_ACCESS);
    o.Attributes = 0; SEC_TRY("named_other_case_sensitive", SECTION_ALL_ACCESS); o.Attributes = OBJ_CASE_INSENSITIVE;
    object_name(&n, "KeainieAnswersEvent"); SEC_TRY("is_an_event", SECTION_MAP_READ);
    object_name(&n, "KeainieAnswersSection");
    if (!pNtOpenSection(&h, SECTION_MAP_READ, &o)) {
        p = NULL; size = 0; st("NtOpenSection/read_handle_cannot_map_write", pNtMapViewOfSection(h, CUR, &p, 0, 0, NULL, &size, 1, 0, PAGE_READWRITE));
        pNtClose(h);
    }
    /* 第二批（ADR 0147 列的「没问过」）：根句柄不是目录、中间一段是 section、\KnownDlls 里的 dll 要别的权限 */
    names_attr(&o, made, object_name(&n, "x")); SEC_TRY("root_is_a_section", SECTION_MAP_READ); DIR_TRY("root_is_a_section", 3);
    names_attr(&o, NULL, object_name(&n, "\\KnownDlls\\ntdll.dll\\x")); SEC_TRY("through_a_section", SECTION_MAP_READ);
    object_name(&n, "\\KnownDlls\\ntdll.dll");
    SEC_TRY("known_dll_write", SECTION_MAP_WRITE); SEC_TRY("known_dll_query", SECTION_QUERY); SEC_TRY("known_dll_all", SECTION_ALL_ACCESS);
    /* 带名字建：重名、OBJ_OPENIF（大小照谁的）、和事件重名、分大小写时只差大小写、建在 \KnownDlls 里 */
    names_attr(&o, root, object_name(&n, "KeainieAnswersSection"));
    CREATE_TRY("named_again", OBJ_CASE_INSENSITIVE, 0x1000); if (s >= 0) pNtClose(h);
    CREATE_TRY("named_again_openif", OBJ_CASE_INSENSITIVE | OBJ_OPENIF, 0x5000);
    if (s >= 0) { section_basic("NtCreateSection/named_again_openif_size", h); pNtClose(h); }
    object_name(&n, "keainieanswersSECTION"); CREATE_TRY("named_other_case_sensitive", 0, 0x1000); if (s >= 0) pNtClose(h);
    object_name(&n, "KeainieAnswersEvent"); CREATE_TRY("named_like_event", OBJ_CASE_INSENSITIVE, 0x1000); if (s >= 0) pNtClose(h);
    CREATE_TRY("named_like_event_openif", OBJ_CASE_INSENSITIVE | OBJ_OPENIF, 0x1000); if (s >= 0) pNtClose(h);
    names_attr(&o, NULL, object_name(&n, "\\KnownDlls\\keainie-answers.dll"));
    CREATE_TRY("named_in_known_dlls", OBJ_CASE_INSENSITIVE, 0x1000); if (s >= 0) pNtClose(h);
    /* 视图还映射着、句柄都关了，名字还在不在；取消映射以后呢 */
    names_attr(&o, root, object_name(&n, "KeainieAnswersMapped")); CREATE_TRY("named_mapped", OBJ_CASE_INSENSITIVE, 0x1000);
    if (s >= 0) {
        p = NULL; size = 0;
        if (!pNtMapViewOfSection(h, CUR, &p, 0, 0, NULL, &size, 1, 0, PAGE_READWRITE)) {
            pNtClose(h); SEC_TRY("named_while_mapped", SECTION_MAP_READ);
            pNtUnmapViewOfSection(CUR, p); SEC_TRY("named_after_unmap", SECTION_MAP_READ);
        } else pNtClose(h);
    }

    names_attr(&o, root, object_name(&n, "KeainieAnswersSection"));
    pNtClose(made); pNtClose(ev);
    SEC_TRY("gone_after_last_close", SECTION_MAP_READ);
    pNtClose(root);
}
