/* SPDX-License-Identifier: MIT
 * 名字空间里的符号链接、会话目录（NtOpenSymbolicLinkObject、NtQuerySymbolicLinkObject，ADR 0185）。probe.c 和 single.c 共用，
 * 放在 q_names.h 后面（用它的 object_name、names_attr）。
 * 用到的人先备好：pNtOpenSymbolicLinkObject、pNtQuerySymbolicLinkObject、pNtOpenDirectoryObject、pNtCreateEvent、pNtClose；
 * 准备动作 named_objects（会话的 BaseNamedObjects 在哪，host.h）。
 * 依据：文档「ZwOpenSymbolicLinkObject」（3 个参数，同 ZwOpenDirectoryObject）、「ZwQuerySymbolicLinkObject」（句柄、放目标的
 * UNICODE_STRING、实际多长；放不下答 STATUS_BUFFER_TOO_SMALL）；「Kernel object namespaces」：每个会话有自己的名字空间，
 * 「Global\」「Local\」前缀分大小写，「Session\」系统留着用；会话 0 只给服务用，第一个登录的用户是会话 1。
 * 答案不能带会话号：链接指到哪只说是不是会话目录本身、是不是 \BaseNamedObjects、是不是 \Sessions\BNOLINKS。 */

/* 打开链接只要「查询」（文档「Symbolic link access rights」的 SYMBOLIC_LINK_QUERY）：标准答案机是管理员，
 * 普通用户、没提权时会话目录里的链接没有 READ_CONTROL，用 GENERIC_READ 打开答 C0000022（ADR 0195）。
 * 只要查询两种账号都打得开，答案一样；GENERIC_READ 单问一道（local_generic_read），两种答案都算对。 */
#define LINK_QUERY 0x1
#define LINK_GENERIC_READ 0x80000000
static WCHAR link_text[128];

/* UNICODE_STRING 和一个 ASCII 名字一样不一样（分大小写） */
static int link_is(const USTR *u, const char *s)
{
    size_t i, n = 0;
    while (s[n]) n++; /* 单题的 dll 不带 C 库，没有 strlen */
    if (u->Length != n * 2) return 0;
    for (i = 0; i < n; i++) if (u->Buffer[i] != (WCHAR)(unsigned char)s[i]) return 0;
    return 1;
}

/* 打开 root 下的一个链接，说状态；打开了再查它指到哪 */
static void link_ask(const char *id, HANDLE root, const char *name, ULONG attributes)
{
    struct object_name n; OATTR o; HANDLE h = NULL; NTS s; USTR target; ULONG got = 0;
    names_attr(&o, root, object_name(&n, name)); o.Attributes = attributes;
    s = pNtOpenSymbolicLinkObject(&h, LINK_QUERY, &o);
    if (s) { SAY(id, "%08lX", CODE(s)); return; }
    target.Buffer = link_text; target.Length = 0; target.MaximumLength = sizeof(link_text);
    s = pNtQuerySymbolicLinkObject(h, &target, &got);
    SAY(id, "00000000 query=%08lX session=%d global=%d bnolinks=%d", CODE(s), link_is(&target, named_objects()),
        link_is(&target, "\\BaseNamedObjects"), link_is(&target, "\\Sessions\\BNOLINKS"));
    pNtClose(h);
}

/* 查一个链接指到哪：放目标的地方先填满 a5a5，Length 先填 5a5a，实际多长先填 a5a5a5a5。
 * after 是目标后面那个字（\BaseNamedObjects 17 个字，第 17 个），看写没写结尾的 0 */
static void link_query_ask(const char *id, HANDLE h, USHORT max, int with_returned)
{
    USTR target; ULONG got = 0xa5a5a5a5; NTS s; int i;
    for (i = 0; i < 128; i++) link_text[i] = 0xa5a5;
    target.Buffer = link_text; target.Length = 0x5a5a; target.MaximumLength = max;
    s = pNtQuerySymbolicLinkObject(h, &target, with_returned ? &got : NULL);
    SAY(id, "%08lX length=%x max=%x returned=%lx first=%x after=%x", CODE(s), target.Length, target.MaximumLength,
        (unsigned long)got, link_text[0], link_text[17]);
}

/* 经 root 下的 name 建一个事件（OBJECT_ATTRIBUTES 的属性给 attributes），成功时句柄放进 *made */
static NTS link_event(HANDLE root, const char *name, ULONG attributes, HANDLE *made)
{
    struct object_name n; OATTR o; HANDLE h = NULL; NTS s;
    names_attr(&o, root, object_name(&n, name)); o.Attributes = attributes;
    s = pNtCreateEvent(&h, 0x1F0003, &o, 0, 0);
    *made = s >= 0 ? h : NULL;
    return s;
}

static void q_link(void)
{
    HANDLE root = NULL, h, made, again, ev; struct object_name n; OATTR o; NTS s, s2; char path[96];

    /* 会话的 BaseNamedObjects，名字都相对它来问 */
    names_attr(&o, NULL, object_name(&n, named_objects()));
    if (pNtOpenDirectoryObject(&root, 3, &o)) { SAY("NtOpenSymbolicLinkObject/session_directory", "no_root"); return; }

    /* 会话目录里的三个链接；名字分大小写，给了 OBJ_CASE_INSENSITIVE 才不分 */
    link_ask("NtOpenSymbolicLinkObject/local", root, "Local", 0);
    link_ask("NtOpenSymbolicLinkObject/global", root, "Global", 0);
    link_ask("NtOpenSymbolicLinkObject/session", root, "Session", 0);
    link_ask("NtOpenSymbolicLinkObject/local_lowercase", root, "local", 0);
    link_ask("NtOpenSymbolicLinkObject/local_lowercase_insensitive", root, "local", OBJ_CASE_INSENSITIVE);
    /* 链接后面再走一段：Local 指回会话目录，里面还有 Global */
    link_ask("NtOpenSymbolicLinkObject/global_through_local", root, "Local\\Global", 0);
    /* 用 GENERIC_READ 打开：管理员打得开，普通用户答 C0000022（要 READ_CONTROL），两种都算对 */
    names_attr(&o, root, object_name(&n, "Local")); h = NULL;
    s = pNtOpenSymbolicLinkObject(&h, LINK_GENERIC_READ, &o);
    st("NtOpenSymbolicLinkObject/local_generic_read", s);
    if (!s) pNtClose(h);
    /* \BaseNamedObjects 里的 Local；会话目录本身不是链接；没有的 */
    link_ask("NtOpenSymbolicLinkObject/global_directory_local", NULL, "\\BaseNamedObjects\\Local", 0);
    link_ask("NtOpenSymbolicLinkObject/global_directory_global", NULL, "\\BaseNamedObjects\\Global", 0);
    link_ask("NtOpenSymbolicLinkObject/global_directory_session", NULL, "\\BaseNamedObjects\\Session", 0);
    /* \Sessions\BNOLINKS 里按自己的会话号起名的链接（会话 0 的会话目录是 \BaseNamedObjects，链接叫 0） */
    { const char *a = named_objects(), *pre = "\\Sessions\\BNOLINKS\\"; size_t i = 0, j = 0;
      while (pre[i]) { path[i] = pre[i]; i++; }
      if (a[1] == 'S') for (j = 10; a[j] && a[j] != '\\' && i < 40; j++) path[i++] = a[j]; /* \Sessions\ 后面的数 */
      else path[i++] = '0';
      path[i] = 0; }
    link_ask("NtOpenSymbolicLinkObject/own_session_in_bnolinks", NULL, path, 0);
    link_ask("NtOpenSymbolicLinkObject/session_directory_itself", NULL, named_objects(), 0);
    link_ask("NtOpenSymbolicLinkObject/missing", root, "KeainieMissingLink", 0);
    /* 会话 0 的会话目录（Wine 摆的是指向 \BaseNamedObjects 的链接） */
    link_ask("NtOpenSymbolicLinkObject/sessions_0_bno", NULL, "\\Sessions\\0\\BaseNamedObjects", OBJ_CASE_INSENSITIVE);

    /* 当目录打开：最后一段是链接时跟着走 */
    { HANDLE d = NULL;
#define LINK_DIR(id, r, name) do { names_attr(&o, r, object_name(&n, name)); d = NULL; s = pNtOpenDirectoryObject(&d, 3, &o); \
        st("NtOpenDirectoryObject/" id, s); if (!s) pNtClose(d); } while (0)
      LINK_DIR("through_local", root, "Local");
      LINK_DIR("through_global", root, "Global");
      LINK_DIR("through_session_link", root, "Session");
      LINK_DIR("sessions", NULL, "\\Sessions");
      LINK_DIR("sessions_bnolinks", NULL, "\\Sessions\\BNOLINKS");
      LINK_DIR("sessions_0_bno", NULL, "\\Sessions\\0\\BaseNamedObjects");
#undef LINK_DIR
    }

    /* 经链接建事件：kernel32 带名字建东西时给的就是「Local\名字」，属性里没有 OBJ_CASE_INSENSITIVE */
    s = link_event(root, "Local\\KeainieLinkLocal", 0, &made);
    s2 = link_event(root, "KeainieLinkLocal", OBJ_OPENIF, &again);
    SAY("NtCreateEvent/through_local", "%08lX plain=%08lX", CODE(s), CODE(s2));
    if (made) pNtClose(made);
    if (again) pNtClose(again);
    s = link_event(root, "Global\\KeainieLinkGlobal", 0, &made);
    s2 = link_event(NULL, "\\BaseNamedObjects\\KeainieLinkGlobal", OBJ_OPENIF, &again);
    SAY("NtCreateEvent/through_global", "%08lX absolute=%08lX", CODE(s), CODE(s2));
    if (made) pNtClose(made);
    if (again) pNtClose(again);
    s = link_event(root, "local\\KeainieLinkLower", 0, &made); st("NtCreateEvent/through_local_lowercase", s);
    if (made) pNtClose(made);
    s = link_event(root, "local\\KeainieLinkLower", OBJ_CASE_INSENSITIVE, &made); st("NtCreateEvent/through_local_lowercase_insensitive", s);
    if (made) pNtClose(made);
    { const char *a = named_objects(), *b = "\\Local\\Local\\KeainieLinkTwice"; size_t i = 0, j = 0;
      while (a[i] && i < 60) { path[i] = a[i]; i++; }
      while (b[j]) { path[i + j] = b[j]; j++; }
      path[i + j] = 0; }
    s = link_event(NULL, path, 0, &made); st("NtCreateEvent/through_local_twice", s);
    if (made) pNtClose(made);
    /* 和链接同名：建、给了 OBJ_OPENIF 也建 */
    s = link_event(root, "Local", 0, &made); st("NtCreateEvent/named_like_link", s);
    if (made) pNtClose(made);
    s = link_event(root, "Local", OBJ_OPENIF, &made); st("NtCreateEvent/named_like_link_openif", s);
    if (made) pNtClose(made);

    /* 查链接指到哪的细节，拿 Global（指向 \BaseNamedObjects，34 个字节） */
    names_attr(&o, root, object_name(&n, "Global")); h = NULL;
    if (!pNtOpenSymbolicLinkObject(&h, LINK_QUERY, &o)) {
        link_query_ask("NtQuerySymbolicLinkObject/big_buffer", h, 256, 1);
        link_query_ask("NtQuerySymbolicLinkObject/exact_buffer", h, 34, 1);
        link_query_ask("NtQuerySymbolicLinkObject/room_for_zero", h, 36, 1);
        link_query_ask("NtQuerySymbolicLinkObject/one_short", h, 32, 1);
        link_query_ask("NtQuerySymbolicLinkObject/odd_buffer", h, 33, 1);
        link_query_ask("NtQuerySymbolicLinkObject/zero_buffer", h, 0, 1);
        link_query_ask("NtQuerySymbolicLinkObject/small_no_returned", h, 10, 0);
        link_query_ask("NtQuerySymbolicLinkObject/big_no_returned", h, 256, 0);
        link_query_ask("NtQuerySymbolicLinkObject/exact_no_returned", h, 34, 0);
        pNtClose(h);
    } else SAY("NtQuerySymbolicLinkObject/big_buffer", "no_link");
    /* 打开时一点权限都不要；只要 READ_CONTROL（没有查询权限）的句柄（普通用户打不开，答 open=C0000022，也算对）；不是链接的句柄、关掉了的 */
    names_attr(&o, root, object_name(&n, "Global")); h = NULL;
    s = pNtOpenSymbolicLinkObject(&h, 0, &o);
    st("NtOpenSymbolicLinkObject/zero_access", s);
    if (!s) pNtClose(h);
    h = NULL;
    s = pNtOpenSymbolicLinkObject(&h, 0x00020000, &o);
    if (!s) { link_query_ask("NtQuerySymbolicLinkObject/no_query_access", h, 256, 1); pNtClose(h); }
    else SAY("NtQuerySymbolicLinkObject/no_query_access", "open=%08lX", CODE(s));
    ev = NULL;
    if (!pNtCreateEvent(&ev, 0x1F0003, NULL, 0, 0)) { link_query_ask("NtQuerySymbolicLinkObject/event", ev, 256, 1); pNtClose(ev); }
    link_query_ask("NtQuerySymbolicLinkObject/root_directory", root, 256, 1);
    pNtClose(root);
    link_query_ask("NtQuerySymbolicLinkObject/closed", root, 256, 1);
}
