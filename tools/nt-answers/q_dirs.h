/* SPDX-License-Identifier: MIT
 * 程序自己建的对象目录、符号链接，有名字的完成端口，完成端口和排队的调用用的「预留」。只放整卷，只问 64 位。
 * 依据（文档名）：「Kernel object namespaces」「Object Directories」「CreatePrivateNamespaceW」「ZwCreateDirectoryObject function」「ZwMakeTemporaryObject function」
 * 「ZwOpenSymbolicLinkObject function」「Directory Object Access Rights」「I/O Completion Ports」「PostQueuedCompletionStatus function」「QueueUserAPC2 function」。
 * 没有公开文档的 Nt 函数参数次序参照 Wine 的 include/winternl.h（LGPL，只取接口）；怎么答以真 Windows 为准。
 * 跨进程的几题：照自己的命令行再开一个自己，环境变量 KN_OD_CHILD 说它做哪一样。 */
#define OD_LIST(X) \
 X(NtCreateDirectoryObject, (HANDLE *, ACCESS_MASK, OATTR *)) X(NtOpenDirectoryObject, (HANDLE *, ACCESS_MASK, OATTR *)) \
 X(NtCreateSymbolicLinkObject, (HANDLE *, ACCESS_MASK, OATTR *, USTR *)) X(NtOpenSymbolicLinkObject, (HANDLE *, ACCESS_MASK, OATTR *)) \
 X(NtQuerySymbolicLinkObject, (HANDLE, USTR *, ULONG *)) X(NtMakeTemporaryObject, (HANDLE)) X(NtMakePermanentObject, (HANDLE)) \
 X(NtOpenEvent, (HANDLE *, ACCESS_MASK, OATTR *)) X(NtCreateEvent, (HANDLE *, ACCESS_MASK, OATTR *, int, BOOLEAN)) X(NtQueryObject, (HANDLE, int, void *, ULONG, ULONG *)) \
 X(NtCreateSection, (HANDLE *, ACCESS_MASK, OATTR *, LARGE_INTEGER *, ULONG, ULONG, HANDLE)) X(NtOpenSection, (HANDLE *, ACCESS_MASK, OATTR *)) \
 X(NtCreateIoCompletion, (HANDLE *, ACCESS_MASK, OATTR *, ULONG)) X(NtOpenIoCompletion, (HANDLE *, ACCESS_MASK, OATTR *)) X(NtQueryIoCompletion, (HANDLE, int, void *, ULONG, ULONG *)) \
 X(NtSetIoCompletion, (HANDLE, ULONG_PTR, ULONG_PTR, NTS, ULONG_PTR)) X(NtSetIoCompletionEx, (HANDLE, HANDLE, ULONG_PTR, ULONG_PTR, NTS, ULONG_PTR)) \
 X(NtRemoveIoCompletion, (HANDLE, ULONG_PTR *, ULONG_PTR *, IOSB *, LARGE_INTEGER *)) X(NtAllocateReserveObject, (HANDLE *, OATTR *, int)) \
 X(NtQueueApcThreadEx, (HANDLE, HANDLE, void *, void *, void *, void *)) X(NtWaitForSingleObject, (HANDLE, BOOLEAN, LARGE_INTEGER *)) X(NtClose, (HANDLE))
#define X(n, a) static NTS (NTAPI *od_##n) a;
OD_LIST(X)
#undef X
static int od_get(void)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    int all = 1;
#define X(n, a) od_##n = (void *)GetProcAddress(nt, #n); if (!od_##n) { fprintf(stderr, "没有 %s\n", #n); all = 0; }
    OD_LIST(X)
#undef X
    return all;
}
static OATTR *od_oa(const WCHAR *name, HANDLE root, ULONG attributes)
{
    static struct { OATTR o; USTR u; } a[4];
    static int at;
    int i = at++ & 3;
    a[i].u.Buffer = (WCHAR *)name;
    a[i].u.Length = name ? (USHORT)(2 * wcslen(name)) : 0;
    a[i].u.MaximumLength = a[i].u.Length + 2;
    memset(&a[i].o, 0, sizeof(OATTR));
    a[i].o.Length = sizeof(OATTR);
    a[i].o.RootDirectory = root;
    a[i].o.ObjectName = name ? &a[i].u : NULL;
    a[i].o.Attributes = attributes;
    return &a[i].o;
}
static USTR *od_us(const WCHAR *text)
{
    static USTR u[4];
    static int at;
    USTR *s = &u[at++ & 3];
    s->Buffer = (WCHAR *)text;
    s->Length = (USHORT)(2 * wcslen(text));
    s->MaximumLength = s->Length + 2;
    return s;
}
static unsigned long od_access(HANDLE h)
{
    ULONG i[14] = { 0 };
    return od_NtQueryObject(h, 0, i, 0x38, NULL) ? 0xffffffff : i[1];
}
static const char *od_type(HANDLE h)
{
    static char out[60];
    static ULONG64 b[0x80];
    ULONG r;
    USTR *u = (USTR *)b;
    memset(b, 0, sizeof(b));
    NTS s = od_NtQueryObject(h, 2, b, sizeof(b), &r);
    if (s) snprintf(out, sizeof(out), "%08lX", CODE(s));
    else snprintf(out, sizeof(out), "%.*ls", u->Length / 2, u->Buffer);
    return out;
}
/* 建出来的、打开出来的句柄关掉，只留状态 */
#define OD_ST(id, call) do { h = NULL; s = call; SAY(id, "%08lX", CODE(s)); if (s >= 0 && h) od_NtClose(h); } while (0)
#define OD_AC(id, call) do { h = NULL; s = call; SAY(id, "%08lX access=%lx", CODE(s), s >= 0 ? od_access(h) : 0); if (s >= 0 && h) od_NtClose(h); } while (0)

static WCHAR od_dir[80], od_path[4][120];
static const WCHAR *od_in(const WCHAR *last)
{
    static int at;
    WCHAR *p = od_path[at++ & 3];
    swprintf(p, 120, L"%ls\\%ls", od_dir, last);
    return p;
}

static void od_directories(void)
{
    NTS s;
    HANDLE d, d2, e, h, weak;
    LARGE_INTEGER zero = { .QuadPart = 0 };
    s = od_NtCreateDirectoryObject(&d, 0xf000f, NULL);
    SAY("NtCreateDirectoryObject/unnamed", "%08lX access=%lx type=%s", CODE(s), od_access(d), od_type(d));
    s = od_NtCreateDirectoryObject(&d2, 0xf000f, od_oa(L"inner", d, 0x40));
    SAY("NtCreateDirectoryObject/inner", "%08lX", CODE(s));
    OD_ST("NtCreateDirectoryObject/again", od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"INNER", d, 0x40)));
    OD_ST("NtCreateDirectoryObject/again_case", od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"INNER", d, 0)));
    /* 事件给没给 OBJ_CASE_INSENSITIVE 有分别：目录在的时候，只差大小写的事件建不建得成；走过目录时又怎么比 */
    OD_ST("NtCreateDirectoryObject/event_other_case_beside", od_NtCreateEvent(&h, 0x1f0003, od_oa(L"INNER", d, 0), 0, 0));
    OD_ST("NtCreateDirectoryObject/walk_other_case", od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"INNER\\sub", d, 0)));
    OD_ST("NtCreateDirectoryObject/event_walk_other_case", od_NtCreateEvent(&h, 0x1f0003, od_oa(L"INNER\\sub", d, 0), 0, 0));
    OD_ST("NtCreateDirectoryObject/open_if", od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"INNER", d, 0xc0)));
    OD_ST("NtCreateDirectoryObject/permanent", od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"forever", d, 0x50)));
    OD_ST("NtCreateDirectoryObject/permanent_unnamed", od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(NULL, 0, 0x10)));
    s = od_NtCreateDirectoryObject(NULL, 0xf000f, NULL);
    SAY("NtCreateDirectoryObject/null_out", "%08lX", CODE(s));
    OD_ST("NtCreateDirectoryObject/missing_parent", od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"a\\b", d, 0x40)));
    OD_ST("NtCreateDirectoryObject/empty_name", od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"", d, 0x40)));
    OD_ST("NtCreateDirectoryObject/trailing_slash", od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"slash\\", d, 0x40)));
    OD_AC("NtCreateDirectoryObject/access_0", od_NtCreateDirectoryObject(&h, 0, NULL));
    OD_AC("NtCreateDirectoryObject/generic_read", od_NtCreateDirectoryObject(&h, 0x80000000, NULL));
    OD_AC("NtCreateDirectoryObject/generic_write", od_NtCreateDirectoryObject(&h, 0x40000000, NULL));
    OD_AC("NtCreateDirectoryObject/generic_execute", od_NtCreateDirectoryObject(&h, 0x20000000, NULL));
    OD_AC("NtCreateDirectoryObject/generic_all", od_NtCreateDirectoryObject(&h, 0x10000000, NULL));
    OD_AC("NtCreateDirectoryObject/maximum", od_NtCreateDirectoryObject(&h, 0x2000000, NULL));
    OD_AC("NtOpenDirectoryObject/made_generic_read", od_NtOpenDirectoryObject(&h, 0x80000000, od_oa(L"inner", d, 0x40)));
    OD_AC("NtOpenDirectoryObject/made_maximum", od_NtOpenDirectoryObject(&h, 0x2000000, od_oa(L"inner", d, 0x40)));
    OD_ST("NtOpenDirectoryObject/made_no_access", od_NtOpenDirectoryObject(&h, 0, od_oa(L"inner", d, 0x40)));
    s = od_NtCreateEvent(&e, 0x1f0003, od_oa(L"beta", d, 0x40), 0, 0);
    SAY("NtCreateDirectoryObject/event_inside", "%08lX", CODE(s));
    OD_ST("NtCreateDirectoryObject/event_found", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"BETA", d, 0x40)));
    OD_ST("NtCreateDirectoryObject/event_case", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"BETA", d, 0)));
    OD_ST("NtCreateDirectoryObject/like_event", od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"beta", d, 0x40)));
    OD_ST("NtCreateDirectoryObject/like_event_open_if", od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"beta", d, 0xc0)));
    s = od_NtWaitForSingleObject(d, 0, &zero);
    SAY("NtCreateDirectoryObject/wait", "%08lX", CODE(s));
    /* 目录的句柄少了哪种权限，在里头找、建就不行（文档「Directory Object Access Rights」：查 1、走过 2、建对象 4、建下级 8） */
    for (int i = 0; i < 4; i++) {
        char id[80];
        DuplicateHandle(CUR, d, CUR, &weak, 1u << i, FALSE, 0);
        h = NULL; s = od_NtOpenEvent(&h, 0x1f0003, od_oa(L"beta", weak, 0x40)); if (!s) od_NtClose(h);
        h = NULL; NTS made = od_NtCreateEvent(&h, 0x1f0003, od_oa(L"weak", weak, 0x40), 0, 0); if (!made) od_NtClose(h);
        h = NULL; NTS sub = od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"weakdir", weak, 0x40)); if (!sub) od_NtClose(h);
        snprintf(id, sizeof(id), "NtCreateDirectoryObject/handle_with_only_%d", 1 << i);
        SAY(id, "find=%08lX event=%08lX directory=%08lX", CODE(s), CODE(made), CODE(sub));
        od_NtClose(weak);
    }
    /* 目录的句柄都关了，里头的东西还开着：名字没了；再建一个同名的，里头是空的 */
    {
        HANDLE a, inside, b;
        od_NtCreateDirectoryObject(&a, 0xf000f, od_oa(od_dir, 0, 0x40));
        od_NtCreateEvent(&inside, 0x1f0003, od_oa(L"gamma", a, 0x40), 0, 0);
        od_NtClose(a);
        OD_ST("NtCreateDirectoryObject/gone_after_close", od_NtOpenDirectoryObject(&h, 0xf000f, od_oa(od_dir, 0, 0x40)));
        OD_ST("NtCreateDirectoryObject/inside_after_close", od_NtOpenEvent(&h, 0x1f0003, od_oa(od_in(L"gamma"), 0, 0x40)));
        s = od_NtCreateDirectoryObject(&b, 0xf000f, od_oa(od_dir, 0, 0x40));
        SAY("NtCreateDirectoryObject/made_anew", "%08lX", CODE(s));
        OD_ST("NtCreateDirectoryObject/anew_is_empty", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"gamma", b, 0x40)));
        OD_ST("NtCreateDirectoryObject/anew_same_name", od_NtCreateEvent(&h, 0x1f0003, od_oa(L"gamma", b, 0x40), 0, 0));
        od_NtClose(b);
        od_NtClose(inside);
    }
    /* 不永久的本来就是临时的；要 DELETE 权限；永久要特权 */
    s = od_NtMakeTemporaryObject(d2);
    SAY("NtMakeTemporaryObject/plain", "%08lX", CODE(s));
    OD_ST("NtMakeTemporaryObject/still_named", od_NtOpenDirectoryObject(&h, 0xf000f, od_oa(L"inner", d, 0x40)));
    s = od_NtMakeTemporaryObject((HANDLE)0x7ffc);
    SAY("NtMakeTemporaryObject/bad_handle", "%08lX", CODE(s));
    { HANDLE unnamed = CreateEventW(NULL, 0, 0, NULL); s = od_NtMakeTemporaryObject(unnamed); SAY("NtMakeTemporaryObject/unnamed", "%08lX", CODE(s)); CloseHandle(unnamed); }
    DuplicateHandle(CUR, d2, CUR, &weak, 1, FALSE, 0);
    s = od_NtMakeTemporaryObject(weak);
    SAY("NtMakeTemporaryObject/no_delete", "%08lX", CODE(s));
    od_NtClose(weak);
    od_NtClose(d2);
    od_NtClose(e);
    od_NtClose(d);
}

static void od_links(void)
{
    NTS s;
    HANDLE d, l, h, e, sub, inside;
    ULONG r;
    WCHAR w[100];
    USTR out = { 0, sizeof(w), w };
    od_NtCreateDirectoryObject(&d, 0xf000f, od_oa(od_dir, 0, 0x40));
    od_NtCreateEvent(&e, 0x1f0003, od_oa(L"beta", d, 0x40), 0, 0);
    od_NtCreateDirectoryObject(&sub, 0xf000f, od_oa(L"sub", d, 0x40));
    od_NtCreateEvent(&inside, 0x1f0003, od_oa(L"deep", sub, 0x40), 0, 0);
    s = od_NtCreateSymbolicLinkObject(&l, 0xf0001, od_oa(L"near", d, 0x40), od_us(L"beta"));
    SAY("NtCreateSymbolicLinkObject/plain", "%08lX access=%lx type=%s", CODE(s), od_access(l), od_type(l));
    r = 0xa5;
    s = od_NtQuerySymbolicLinkObject(l, &out, &r);
    SAY("NtCreateSymbolicLinkObject/read_back", "%08lX len=%x ret=%lx %.*ls", CODE(s), out.Length, (unsigned long)r, out.Length / 2, w);
    /* 指着的不从根写起：跟不过去 */
    OD_ST("NtCreateSymbolicLinkObject/relative_target", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"near", d, 0x40)));
    OD_ST("NtCreateSymbolicLinkObject/again", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"near", d, 0x40), od_us(L"beta")));
    OD_ST("NtCreateSymbolicLinkObject/again_case", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"NEAR", d, 0), od_us(L"beta")));
    OD_ST("NtCreateSymbolicLinkObject/event_other_case_beside", od_NtCreateEvent(&h, 0x1f0003, od_oa(L"NEAR", d, 0), 0, 0));
    /* 给了 OBJ_OPENIF：拿到的是原来那个还是新的，按名字再开又是哪个 */
    {
        HANDLE n = NULL, by = NULL;
        char first[40] = "-", second[40] = "-";
        s = od_NtCreateSymbolicLinkObject(&n, 0xf0001, od_oa(L"near", d, 0xc0), od_us(L"other"));
        if (s >= 0 && !od_NtQuerySymbolicLinkObject(n, &out, NULL)) snprintf(first, sizeof(first), "%.*ls", out.Length / 2, w);
        NTS o = od_NtOpenSymbolicLinkObject(&by, 1, od_oa(L"near", d, 0x40));
        if (!o && !od_NtQuerySymbolicLinkObject(by, &out, NULL)) snprintf(second, sizeof(second), "%.*ls", out.Length / 2, w);
        SAY("NtCreateSymbolicLinkObject/open_if", "%08lX access=%lx target=%s by_name=%s", CODE(s), s >= 0 ? od_access(n) : 0, first, second);
        if (by) od_NtClose(by);
        od_NtClose(l);
        OD_ST("NtCreateSymbolicLinkObject/open_if_after_first_closed", od_NtOpenSymbolicLinkObject(&h, 1, od_oa(L"near", d, 0x40)));
        if (n) od_NtClose(n);
    }
    OD_ST("NtCreateSymbolicLinkObject/open_if_new", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"brand_new", d, 0xc0), od_us(L"other")));
    OD_ST("NtCreateSymbolicLinkObject/open_if_like_event", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"beta", d, 0xc0), od_us(L"other")));
    OD_ST("NtCreateSymbolicLinkObject/gone_after_close", od_NtOpenSymbolicLinkObject(&h, 1, od_oa(L"near", d, 0x40)));
    OD_ST("NtCreateSymbolicLinkObject/like_event", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"beta", d, 0x40), od_us(L"beta")));
    OD_ST("NtCreateSymbolicLinkObject/null_target", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"n1", d, 0x40), NULL));
    { USTR u = { 0, 2, L"" }; OD_ST("NtCreateSymbolicLinkObject/empty_target", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"n2", d, 0x40), &u)); }
    { USTR u = { 0, 0, L"" }; OD_ST("NtCreateSymbolicLinkObject/empty_target_max_0", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"n3", d, 0x40), &u)); }
    { USTR u = { 8, 8, L"beta" }; OD_ST("NtCreateSymbolicLinkObject/target_max_exact", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"n4", d, 0x40), &u)); }
    { USTR u = { 8, 6, L"beta" }; OD_ST("NtCreateSymbolicLinkObject/target_max_short", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"n5", d, 0x40), &u)); }
    { USTR u = { 7, 10, L"beta" }; OD_ST("NtCreateSymbolicLinkObject/target_odd", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"n6", d, 0x40), &u)); }
    { USTR u = { 6, 9, L"beta" }; OD_ST("NtCreateSymbolicLinkObject/target_max_odd", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"n7", d, 0x40), &u)); }
    { USTR u = { 8, 10, NULL }; OD_ST("NtCreateSymbolicLinkObject/target_null_buffer", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"n8", d, 0x40), &u)); }
    s = od_NtCreateSymbolicLinkObject(NULL, 0xf0001, od_oa(L"n9", d, 0x40), od_us(L"beta"));
    SAY("NtCreateSymbolicLinkObject/null_out", "%08lX", CODE(s));
    OD_ST("NtCreateSymbolicLinkObject/unnamed", od_NtCreateSymbolicLinkObject(&h, 0xf0001, NULL, od_us(L"beta")));
    OD_ST("NtCreateSymbolicLinkObject/no_name", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(NULL, 0, 0x40), od_us(L"beta")));
    OD_ST("NtCreateSymbolicLinkObject/empty_name", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"", d, 0x40), od_us(L"beta")));
    OD_ST("NtCreateSymbolicLinkObject/permanent", od_NtCreateSymbolicLinkObject(&h, 0xf0001, od_oa(L"forever", d, 0x50), od_us(L"beta")));
    OD_AC("NtCreateSymbolicLinkObject/access_0", od_NtCreateSymbolicLinkObject(&h, 0, od_oa(L"a0", d, 0x40), od_us(L"beta")));
    OD_AC("NtCreateSymbolicLinkObject/generic_read", od_NtCreateSymbolicLinkObject(&h, 0x80000000, od_oa(L"a1", d, 0x40), od_us(L"beta")));
    OD_AC("NtCreateSymbolicLinkObject/generic_write", od_NtCreateSymbolicLinkObject(&h, 0x40000000, od_oa(L"a2", d, 0x40), od_us(L"beta")));
    OD_AC("NtCreateSymbolicLinkObject/generic_execute", od_NtCreateSymbolicLinkObject(&h, 0x20000000, od_oa(L"a3", d, 0x40), od_us(L"beta")));
    OD_AC("NtCreateSymbolicLinkObject/generic_all", od_NtCreateSymbolicLinkObject(&h, 0x10000000, od_oa(L"a4", d, 0x40), od_us(L"beta")));
    OD_AC("NtCreateSymbolicLinkObject/maximum", od_NtCreateSymbolicLinkObject(&h, 0x2000000, od_oa(L"a5", d, 0x40), od_us(L"beta")));
    /* 跟过去：指着对象、指着目录、指着没有的、绕圈的 */
    od_NtCreateSymbolicLinkObject(&l, 0xf0001, od_oa(L"to_event", d, 0x40), od_us(od_in(L"beta")));
    OD_ST("NtCreateSymbolicLinkObject/followed", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"to_event", d, 0x40)));
    OD_ST("NtCreateSymbolicLinkObject/followed_as_directory", od_NtOpenDirectoryObject(&h, 1, od_oa(L"to_event", d, 0x40)));
    OD_ST("NtCreateSymbolicLinkObject/walk_into_event", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"to_event\\x", d, 0x40)));
    od_NtClose(l);
    od_NtCreateSymbolicLinkObject(&l, 0xf0001, od_oa(L"to_sub", d, 0x40), od_us(od_in(L"sub")));
    OD_ST("NtCreateSymbolicLinkObject/through_directory", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"to_sub\\deep", d, 0x40)));
    OD_ST("NtCreateSymbolicLinkObject/create_through", od_NtCreateEvent(&h, 0x1f0003, od_oa(L"to_sub\\fresh", d, 0x40), 0, 0));
    OD_ST("NtCreateSymbolicLinkObject/create_through_again", od_NtCreateEvent(&h, 0x1f0003, od_oa(L"to_sub\\deep", d, 0x40), 0, 0));
    od_NtClose(l);
    od_NtCreateSymbolicLinkObject(&l, 0xf0001, od_oa(L"to_none", d, 0x40), od_us(od_in(L"no_such")));
    OD_ST("NtCreateSymbolicLinkObject/dangling_open", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"to_none", d, 0x40)));
    OD_ST("NtCreateSymbolicLinkObject/dangling_walk", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"to_none\\x", d, 0x40)));
    /* 建的时候也跟：指着的那个名字还没有，就建在那一头 */
    {
        HANDLE made = NULL;
        s = od_NtCreateEvent(&made, 0x1f0003, od_oa(L"to_none", d, 0x40), 0, 0);
        SAY("NtCreateSymbolicLinkObject/dangling_create", "%08lX", CODE(s));
        OD_ST("NtCreateSymbolicLinkObject/dangling_created_there", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"no_such", d, 0x40)));
        OD_ST("NtCreateSymbolicLinkObject/dangling_create_again", od_NtCreateEvent(&h, 0x1f0003, od_oa(L"to_none", d, 0x40), 0, 0));
        OD_ST("NtCreateSymbolicLinkObject/dangling_create_open_if", od_NtCreateEvent(&h, 0x1f0003, od_oa(L"to_none", d, 0xc0), 0, 0));
        OD_ST("NtCreateSymbolicLinkObject/dangling_create_other_kind", od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"to_none", d, 0x40)));
        if (made) od_NtClose(made);
        OD_ST("NtCreateSymbolicLinkObject/dangling_create_directory", od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"to_none", d, 0x40)));
    }
    od_NtClose(l);
    od_NtCreateSymbolicLinkObject(&l, 0xf0001, od_oa(L"to_far", d, 0x40), od_us(od_in(L"no_dir\\no_such")));
    OD_ST("NtCreateSymbolicLinkObject/dangling_far_open", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"to_far", d, 0x40)));
    OD_ST("NtCreateSymbolicLinkObject/dangling_far_create", od_NtCreateEvent(&h, 0x1f0003, od_oa(L"to_far", d, 0x40), 0, 0));
    od_NtClose(l);
    od_NtCreateSymbolicLinkObject(&l, 0xf0001, od_oa(L"to_near", d, 0x40), od_us(L"beta"));
    OD_ST("NtCreateSymbolicLinkObject/relative_create", od_NtCreateEvent(&h, 0x1f0003, od_oa(L"to_near", d, 0x40), 0, 0));
    OD_ST("NtCreateSymbolicLinkObject/relative_walk", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"to_near\\x", d, 0x40)));
    od_NtClose(l);
    { USTR u = { 0, 2, L"" }; od_NtCreateSymbolicLinkObject(&l, 0xf0001, od_oa(L"to_empty", d, 0x40), &u); }
    OD_ST("NtCreateSymbolicLinkObject/empty_open_directory", od_NtOpenDirectoryObject(&h, 1, od_oa(L"to_empty", d, 0x40)));
    OD_ST("NtCreateSymbolicLinkObject/empty_walk", od_NtOpenDirectoryObject(&h, 1, od_oa(L"to_empty\\BaseNamedObjects", d, 0x40)));
    OD_ST("NtCreateSymbolicLinkObject/empty_open_event", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"to_empty", d, 0x40)));
    od_NtClose(l);
    /* 指着的名字大小写不一样：照程序这次给没给 OBJ_CASE_INSENSITIVE */
    od_NtCreateSymbolicLinkObject(&l, 0xf0001, od_oa(L"to_upper", d, 0x40), od_us(od_in(L"BETA")));
    OD_ST("NtCreateSymbolicLinkObject/target_other_case", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"to_upper", d, 0)));
    OD_ST("NtCreateSymbolicLinkObject/target_other_case_insensitive", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"to_upper", d, 0x40)));
    od_NtClose(l);
    od_NtCreateSymbolicLinkObject(&l, 0xf0001, od_oa(L"loop", d, 0x40), od_us(od_in(L"loop")));
    OD_ST("NtCreateSymbolicLinkObject/loop", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"loop", d, 0x40)));
    OD_ST("NtCreateSymbolicLinkObject/loop_walk", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"loop\\x", d, 0x40)));
    OD_ST("NtCreateSymbolicLinkObject/loop_create", od_NtCreateEvent(&h, 0x1f0003, od_oa(L"loop", d, 0x40), 0, 0));
    od_NtClose(l);
    od_NtClose(inside);
    od_NtClose(sub);
    od_NtClose(e);
    od_NtClose(d);
}

static volatile LONG od_ran;
static void NTAPI od_apc(void *a, void *b, void *c) { od_ran = (LONG)(LONG_PTR)a * 100 + (LONG)(LONG_PTR)b * 10 + (LONG)(LONG_PTR)c; }
static void od_ports(void)
{
    HANDLE d, p, p2, h, rs, apc, weak;
    NTS s, s2, s3;
    ULONG n = 0xa5, r = 0xa5;
    ULONG_PTR k = 0, v = 0;
    IOSB io;
    LARGE_INTEGER z = { .QuadPart = 0 };
    od_NtCreateDirectoryObject(&d, 0xf000f, NULL);
    s = od_NtCreateIoCompletion(&p, 0x1f0003, od_oa(L"port", d, 0x40), 0);
    SAY("NtOpenIoCompletion/create_named", "%08lX type=%s", CODE(s), od_type(p));
    s = od_NtOpenIoCompletion(&p2, 0x1f0003, od_oa(L"PORT", d, 0x40));
    SAY("NtOpenIoCompletion/named", "%08lX access=%lx", CODE(s), od_access(p2));
    od_NtSetIoCompletion(p2, 1, 2, 3, 4);
    s = od_NtRemoveIoCompletion(p, &k, &v, &io, &z);
    SAY("NtOpenIoCompletion/same_port", "%08lX %llx %llx", CODE(s), (unsigned long long)k, (unsigned long long)v);
    od_NtClose(p2);
    OD_ST("NtOpenIoCompletion/create_again", od_NtCreateIoCompletion(&h, 0x1f0003, od_oa(L"port", d, 0x40), 0));
    OD_ST("NtOpenIoCompletion/create_open_if", od_NtCreateIoCompletion(&h, 0x1f0003, od_oa(L"port", d, 0xc0), 0));
    OD_ST("NtOpenIoCompletion/missing", od_NtOpenIoCompletion(&h, 0x1f0003, od_oa(L"no_port", d, 0x40)));
    OD_ST("NtOpenIoCompletion/no_attributes", od_NtOpenIoCompletion(&h, 0x1f0003, NULL));
    OD_ST("NtOpenIoCompletion/as_event", od_NtOpenEvent(&h, 0x1f0003, od_oa(L"port", d, 0x40)));
    OD_ST("NtOpenIoCompletion/no_access", od_NtOpenIoCompletion(&h, 0, od_oa(L"port", d, 0x40)));
    OD_AC("NtOpenIoCompletion/generic_read", od_NtOpenIoCompletion(&h, 0x80000000, od_oa(L"port", d, 0x40)));
    OD_AC("NtOpenIoCompletion/generic_write", od_NtOpenIoCompletion(&h, 0x40000000, od_oa(L"port", d, 0x40)));
    OD_AC("NtOpenIoCompletion/generic_execute", od_NtOpenIoCompletion(&h, 0x20000000, od_oa(L"port", d, 0x40)));
    OD_AC("NtOpenIoCompletion/maximum", od_NtOpenIoCompletion(&h, 0x2000000, od_oa(L"port", d, 0x40)));
    OD_AC("NtCreateIoCompletion/generic_all", od_NtCreateIoCompletion(&h, 0x10000000, NULL, 0));
    OD_AC("NtCreateIoCompletion/access_0", od_NtCreateIoCompletion(&h, 0, NULL, 0));
    od_NtClose(p);
    OD_ST("NtOpenIoCompletion/gone_after_close", od_NtOpenIoCompletion(&h, 0x1f0003, od_oa(L"port", d, 0x40)));
    od_NtClose(d);
    /* 里头有几个包 */
    od_NtCreateIoCompletion(&p, 0x1f0003, NULL, 0);
    s = od_NtQueryIoCompletion(p, 0, &n, 4, &r);
    SAY("NtQueryIoCompletion/none", "%08lX n=%lu ret=%lx", CODE(s), (unsigned long)n, (unsigned long)r);
    od_NtSetIoCompletion(p, 1, 2, 3, 4);
    od_NtSetIoCompletion(p, 1, 2, 3, 4);
    s = od_NtQueryIoCompletion(p, 0, &n, 4, &r);
    SAY("NtQueryIoCompletion/two", "%08lX n=%lu ret=%lx", CODE(s), (unsigned long)n, (unsigned long)r);
    s = od_NtQueryIoCompletion(p, 0, &n, 8, &r); SAY("NtQueryIoCompletion/long", "%08lX", CODE(s));
    s = od_NtQueryIoCompletion(p, 0, &n, 3, &r); SAY("NtQueryIoCompletion/short", "%08lX", CODE(s));
    s = od_NtQueryIoCompletion(p, 1, &n, 4, &r); SAY("NtQueryIoCompletion/class_1", "%08lX", CODE(s));
    s = od_NtQueryIoCompletion(p, 1, &n, 3, &r); SAY("NtQueryIoCompletion/class_1_short", "%08lX", CODE(s));
    s = od_NtQueryIoCompletion((HANDLE)0x7ffc, 0, &n, 4, &r); SAY("NtQueryIoCompletion/bad_handle", "%08lX", CODE(s));
    s = od_NtQueryIoCompletion((HANDLE)0x7ffc, 0, &n, 3, &r); SAY("NtQueryIoCompletion/bad_handle_short", "%08lX", CODE(s));
    s = od_NtQueryIoCompletion(p, 0, NULL, 4, &r); SAY("NtQueryIoCompletion/null_buffer", "%08lX", CODE(s));
    s = od_NtQueryIoCompletion(p, 0, &n, 4, NULL); SAY("NtQueryIoCompletion/null_return", "%08lX", CODE(s));
    { HANDLE e = CreateEventW(NULL, 0, 0, NULL); s = od_NtQueryIoCompletion(e, 0, &n, 4, NULL); SAY("NtQueryIoCompletion/event", "%08lX", CODE(s)); CloseHandle(e); }
    DuplicateHandle(CUR, p, CUR, &weak, 2, FALSE, 0);
    s = od_NtQueryIoCompletion(weak, 0, &n, 4, NULL); SAY("NtQueryIoCompletion/no_right", "%08lX", CODE(s));
    od_NtClose(weak);
    od_NtRemoveIoCompletion(p, &k, &v, &io, &z);
    od_NtRemoveIoCompletion(p, &k, &v, &io, &z);
    /* 预留：同一个预留一次只能有一个包在里头 */
    s = od_NtAllocateReserveObject(&rs, NULL, 1);
    SAY("NtAllocateReserveObject/io_completion", "%08lX access=%lx type=%s", CODE(s), od_access(rs), od_type(rs));
    s = od_NtSetIoCompletionEx(p, rs, 0x11, 0x22, 0x33, 0x44);
    s2 = od_NtSetIoCompletionEx(p, rs, 0x55, 0x22, 0x33, 0x44);
    od_NtQueryIoCompletion(p, 0, &n, 4, NULL);
    k = v = 0; memset(&io, 0, sizeof(io));
    s3 = od_NtRemoveIoCompletion(p, &k, &v, &io, &z);
    SAY("NtSetIoCompletionEx/reserve", "%08lX again=%08lX n=%lu got=%08lX %llx %llx %lx %llx", CODE(s), CODE(s2), (unsigned long)n, CODE(s3), (unsigned long long)k, (unsigned long long)v, CODE(io.u.Status), (unsigned long long)io.Information);
    s = od_NtSetIoCompletionEx(p, rs, 0x11, 0x22, 0x33, 0x44); SAY("NtSetIoCompletionEx/reserve_reused", "%08lX", CODE(s));
    /* 端口关了，里头没拿走的包放开预留 */
    od_NtClose(p);
    od_NtCreateIoCompletion(&p, 0x1f0003, NULL, 0);
    s = od_NtSetIoCompletionEx(p, rs, 0x11, 0x22, 0x33, 0x44); SAY("NtSetIoCompletionEx/after_port_closed", "%08lX", CODE(s));
    /* 预留的句柄关了，包还在 */
    od_NtClose(rs);
    s = od_NtRemoveIoCompletion(p, &k, &v, &io, &z); SAY("NtSetIoCompletionEx/reserve_closed", "%08lX %llx", CODE(s), (unsigned long long)k);
    s = od_NtSetIoCompletionEx(p, NULL, 0x11, 0x22, 0x33, 0x44); SAY("NtSetIoCompletionEx/no_reserve", "%08lX", CODE(s));
    s = od_NtSetIoCompletionEx(p, p, 0x11, 0x22, 0x33, 0x44); SAY("NtSetIoCompletionEx/not_reserve", "%08lX", CODE(s));
    s = od_NtAllocateReserveObject(&apc, NULL, 0); SAY("NtAllocateReserveObject/apc", "%08lX access=%lx type=%s", CODE(s), od_access(apc), od_type(apc));
    s = od_NtSetIoCompletionEx(p, apc, 1, 2, 3, 4); SAY("NtSetIoCompletionEx/apc_reserve", "%08lX", CODE(s));
    s = od_NtSetIoCompletionEx((HANDLE)0x7ffc, apc, 1, 2, 3, 4); SAY("NtSetIoCompletionEx/bad_port", "%08lX", CODE(s));
    s = od_NtAllocateReserveObject(&rs, NULL, 1);
    DuplicateHandle(CUR, p, CUR, &weak, 1, FALSE, 0);
    s = od_NtSetIoCompletionEx(weak, rs, 1, 2, 3, 4); SAY("NtSetIoCompletionEx/port_no_right", "%08lX", CODE(s));
    od_NtClose(weak);
    DuplicateHandle(CUR, rs, CUR, &weak, 1, FALSE, 0);
    s = od_NtSetIoCompletionEx(p, weak, 1, 2, 3, 4); SAY("NtSetIoCompletionEx/reserve_right_1", "%08lX", CODE(s)); if (!s) od_NtRemoveIoCompletion(p, &k, &v, &io, &z);
    od_NtClose(weak);
    DuplicateHandle(CUR, rs, CUR, &weak, 2, FALSE, 0);
    s = od_NtSetIoCompletionEx(p, weak, 1, 2, 3, 4); SAY("NtSetIoCompletionEx/reserve_right_2", "%08lX", CODE(s)); if (!s) od_NtRemoveIoCompletion(p, &k, &v, &io, &z);
    od_NtClose(weak);
    OD_ST("NtAllocateReserveObject/kind_2", od_NtAllocateReserveObject(&h, NULL, 2));
    s = od_NtAllocateReserveObject(NULL, NULL, 1); SAY("NtAllocateReserveObject/null_out", "%08lX", CODE(s));
    OD_ST("NtAllocateReserveObject/named", od_NtAllocateReserveObject(&h, od_oa(od_dir, 0, 0x40), 1));
    s = od_NtWaitForSingleObject(rs, 0, &z); SAY("NtAllocateReserveObject/wait", "%08lX", CODE(s));
    /* 排队的调用用预留 */
    s = od_NtQueueApcThreadEx(CURT, apc, od_apc, (void *)1, (void *)2, (void *)3);
    s2 = od_NtQueueApcThreadEx(CURT, apc, od_apc, (void *)4, (void *)5, (void *)6);
    DWORD slept = SleepEx(0, TRUE);
    SAY("NtQueueApcThreadEx/reserve", "%08lX again=%08lX sleep=%lx ran=%ld", CODE(s), CODE(s2), (unsigned long)slept, (long)od_ran);
    s = od_NtQueueApcThreadEx(CURT, apc, od_apc, (void *)7, (void *)8, (void *)9);
    SleepEx(0, TRUE);
    SAY("NtQueueApcThreadEx/reserve_reused", "%08lX ran=%ld", CODE(s), (long)od_ran);
    s = od_NtQueueApcThreadEx(CURT, rs, od_apc, (void *)7, (void *)8, (void *)9); SAY("NtQueueApcThreadEx/io_reserve", "%08lX", CODE(s)); SleepEx(0, TRUE);
    s = od_NtQueueApcThreadEx(CURT, (HANDLE)0x7ffc, od_apc, (void *)7, (void *)8, (void *)9); SAY("NtQueueApcThreadEx/bad_reserve", "%08lX", CODE(s)); SleepEx(0, TRUE);
    od_NtClose(rs);
    od_NtClose(apc);
    od_NtClose(p);
}

/* 子进程做的：退出码一位一样 */
static DWORD od_child(int what)
{
    HANDLE d = 0, e = 0, m = 0, h = 0;
    DWORD got = 0;
    if (what == 1) {
        if (!od_NtOpenDirectoryObject(&d, 0xf, od_oa(od_dir, 0, 0x40))) got |= 1;
        if (!od_NtOpenEvent(&e, 0x1f0003, od_oa(L"beta", d, 0x40)) && SetEvent(e)) got |= 2;
        if (!od_NtOpenEvent(&h, 0x1f0003, od_oa(od_in(L"BETA"), 0, 0x40))) got |= 4;
        if (!od_NtOpenSection(&m, 0xf001f, od_oa(L"memory", d, 0x40))) {
            char *p = MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 0);
            if (p && !strcmp(p, "hello")) got |= 8;
            if (p) strcpy(p, "world");
        }
        if (od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(od_dir, 0, 0x40)) == (NTS)0xC0000035) got |= 0x10;
        if (od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(od_dir, 0, 0xc0)) == 0x40000000) got |= 0x20;
        if (!od_NtOpenEvent(&h, 0x1f0003, od_oa(L"sub\\deep", d, 0x40))) got |= 0x40;
        if (!od_NtOpenEvent(&h, 0x1f0003, od_oa(L"to_sub\\deep", d, 0x40))) got |= 0x80;
        if (od_NtCreateEvent(&h, 0x1f0003, od_oa(L"beta", d, 0x40), 0, 0) == (NTS)0xC0000035) got |= 0x100;
        if (od_NtOpenEvent(&h, 0x1f0003, od_oa(L"gone", d, 0x40)) == (NTS)0xC0000034) got |= 0x200;
        { WCHAR w[100] = { 0 }; USTR u = { 0, sizeof(w), w }; HANDLE l; if (!od_NtOpenSymbolicLinkObject(&l, 1, od_oa(L"to_sub", d, 0x40)) && !od_NtQuerySymbolicLinkObject(l, &u, NULL) && !wcscmp(w, od_in(L"sub"))) got |= 0x400; }
        if (od_NtOpenEvent(&h, 0x1f0003, od_oa(L"sub", d, 0x40)) == (NTS)0xC0000024) got |= 0x800;
        return got;
    }
    if (what == 2) {        /* 子进程建的，父进程看得见；子进程没了就没了 */
        WCHAR name[40];
        od_NtOpenDirectoryObject(&d, 0xf, od_oa(od_dir, 0, 0x40));
        swprintf(name, 40, L"kn_od_go");
        if (od_NtCreateDirectoryObject(&h, 0xf000f, od_oa(L"childs", d, 0x40))) return 1;
        if (od_NtCreateEvent(&e, 0x1f0003, od_oa(L"childs\\ready", d, 0x40), 0, 0)) return 2;
        if (od_NtOpenEvent(&m, 0x1f0003, od_oa(L"go", d, 0x40))) return 3;
        SetEvent(m);
        return WaitForSingleObject(e, 5000) ? 4 : 0x77;
    }
    return 0xbad;
}
static PROCESS_INFORMATION od_spawn(int what)
{
    char self[MAX_PATH], line[2 * MAX_PATH], role[10];
    STARTUPINFOA si = { sizeof(si) };
    PROCESS_INFORMATION pi = { 0 };
    snprintf(role, sizeof(role), "%d", what);
    SetEnvironmentVariableA("KN_OD_CHILD", role);
    SetEnvironmentVariableW(L"KN_OD_DIR", od_dir);
    GetModuleFileNameA(NULL, self, MAX_PATH);
    snprintf(line, sizeof(line), "%s", GetCommandLineA());
    CreateProcessA(self, line, NULL, NULL, FALSE, 0, NULL, NULL, &si, &pi);
    SetEnvironmentVariableA("KN_OD_CHILD", NULL);
    return pi;
}
static void od_across(void)
{
    HANDLE d, sub, deep, e, m, l, gone, go, h;
    LARGE_INTEGER size = { .QuadPart = 0x1000 };
    DWORD code = 0;
    NTS s;
    od_NtCreateDirectoryObject(&d, 0xf000f, od_oa(od_dir, 0, 0x40));
    od_NtCreateEvent(&e, 0x1f0003, od_oa(L"beta", d, 0x40), 0, 0);
    od_NtCreateEvent(&gone, 0x1f0003, od_oa(L"gone", d, 0x40), 0, 0);
    od_NtClose(gone);
    od_NtCreateSection(&m, 0xf001f, od_oa(L"memory", d, 0x40), &size, PAGE_READWRITE, SEC_COMMIT, NULL);
    char *p = MapViewOfFile(m, FILE_MAP_ALL_ACCESS, 0, 0, 0);
    if (p) strcpy(p, "hello");
    od_NtCreateDirectoryObject(&sub, 0xf000f, od_oa(L"sub", d, 0x40));
    od_NtCreateEvent(&deep, 0x1f0003, od_oa(L"deep", sub, 0x40), 0, 0);
    od_NtCreateSymbolicLinkObject(&l, 0xf0001, od_oa(L"to_sub", d, 0x40), od_us(od_in(L"sub")));
    PROCESS_INFORMATION c = od_spawn(1);
    if (WaitForSingleObject(c.hProcess, 10000)) TerminateProcess(c.hProcess, 0xdead);
    GetExitCodeProcess(c.hProcess, &code);
    SAY("NtCreateDirectoryObject/xp_child_sees", "%lx set=%lx memory=%.5s", (unsigned long)code, (unsigned long)WaitForSingleObject(e, 0), p ? p : "-");
    CloseHandle(c.hProcess); CloseHandle(c.hThread);
    od_NtCreateEvent(&go, 0x1f0003, od_oa(L"go", d, 0x40), 1, 0);
    c = od_spawn(2);
    HANDLE both[2] = { go, c.hProcess };
    DWORD w = WaitForMultipleObjects(2, both, FALSE, 10000);
    h = NULL;
    s = od_NtOpenEvent(&h, 0x1f0003, od_oa(L"childs\\ready", d, 0x40));
    SAY("NtCreateDirectoryObject/xp_childs_directory", "wait=%lx open=%08lX", (unsigned long)w, CODE(s));
    if (!s) { SetEvent(h); od_NtClose(h); }
    if (WaitForSingleObject(c.hProcess, 10000)) TerminateProcess(c.hProcess, 0xdead);
    GetExitCodeProcess(c.hProcess, &code);
    SAY("NtCreateDirectoryObject/xp_child_done", "%lx", (unsigned long)code);
    OD_ST("NtCreateDirectoryObject/xp_gone_after_exit", od_NtOpenDirectoryObject(&h, 1, od_oa(L"childs", d, 0x40)));
    CloseHandle(c.hProcess); CloseHandle(c.hThread);
    if (p) UnmapViewOfFile(p);
    od_NtClose(go); od_NtClose(l); od_NtClose(deep); od_NtClose(sub); od_NtClose(m); od_NtClose(e); od_NtClose(d);
}
static void q_dirs(void)
{
    char role[10];
    NTS s;
    if (sizeof(void *) != 8 || !od_get()) return;
    if (GetEnvironmentVariableA("KN_OD_CHILD", role, sizeof(role))) {
        GetEnvironmentVariableW(L"KN_OD_DIR", od_dir, 80);
        ExitProcess(od_child(atoi(role)));
    }
    swprintf(od_dir, 80, L"\\BaseNamedObjects\\kn_q_dir_%lx", (unsigned long)GetCurrentProcessId());
    od_directories();
    od_links();
    od_ports();
    od_across();
    /* 永久的要特权（文档「ZwMakeTemporaryObject」说的那一位）；真 Windows 上连句柄都不看 */
    s = od_NtMakePermanentObject((HANDLE)0x7ffc);
    SAY("NtMakePermanentObject/bad_handle", "%08lX", CODE(s));
}
