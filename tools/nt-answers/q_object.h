/* SPDX-License-Identifier: MIT
 * 查、设句柄和对象的信息（NtQueryObject、NtSetInformationObject，ADR 0183）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 用到的人先备好：pNtQueryObject、pNtSetInformationObject、pNtCreateEvent、pNtDuplicateObject、pNtClose；准备动作 weaker_handle。
 * 依据：文档「NtQueryObject function (winternl.h)」「ZwQueryObject function (ntifs.h)」：5 个参数（句柄、类、放在哪、多大、实际多大）；
 * 「OBJECT_INFORMATION_CLASS」：第 0 类是 PUBLIC_OBJECT_BASIC_INFORMATION（Attributes、GrantedAccess、HandleCount、PointerCount、
 * 10 个保留的 ULONG，共 56 字节），第 2 类是类型名；放不下答 STATUS_INFO_LENGTH_MISMATCH。
 * 「SetHandleInformation」「GetHandleInformation」：句柄有「子进程继承」「保护不让关」两个标志。kernel32 查、设这两个标志用的是
 * 第 4 类：两个 BOOLEAN，先继承、后保护。这一类没有公开文档，编号和排法参照 Wine 的头文件（include/winternl.h 的
 * ObjectDataInformation、OBJECT_DATA_INFORMATION，LGPL，只取接口），怎么答都以真 Windows 的答案为准。
 * NtSetInformationObject 的参数照 NtQueryObject 的前 4 个（Wine 的 ntdll 也是这样）。
 * PointerCount 和保留的那几个 ULONG 是内核自己的计数，不问。第 2 类（类型名）以后再问。 */

#define OBJ_BASIC 0
#define OBJ_FLAGS 4
#define OBJ_INHERIT_ATTRIBUTE 2
static BYTE obj_buf[64];
static ULONG obj_ret;

/* 新建一个事件，什么权限都有；attributes 是 OBJECT_ATTRIBUTES 里的（2 是 OBJ_INHERIT，文档「OBJECT_ATTRIBUTES」） */
static HANDLE obj_event(ULONG attributes)
{
    HANDLE h = NULL; OATTR o;
    memset(&o, 0, sizeof(o)); o.Length = sizeof(o); o.Attributes = attributes;
    return pNtCreateEvent(&h, 0x1F0003, &o, 0, 0) ? NULL : h;
}

/* 查一类；放回答的地方先填满 a5，实际多大先填 a5a5a5a5，看哪些被写了 */
static NTS obj_query(HANDLE h, ULONG class, void *buf, ULONG len, ULONG *ret)
{
    memset(obj_buf, 0xa5, sizeof(obj_buf)); obj_ret = 0xa5a5a5a5;
    return pNtQueryObject(h, class, buf, len, ret);
}
#define OBJ_U(i) ((unsigned long)((ULONG *)obj_buf)[i])
#define OBJ_FLAGS_SAY(id, s) SAY(id, "%08lX ret=%lx inherit=%x protect=%x next=%x", CODE(s), (unsigned long)obj_ret, obj_buf[0], obj_buf[1], obj_buf[2])
#define OBJ_BASIC_SAY(id, s) SAY(id, "%08lX ret=%lx attributes=%lx access=%lx handles=%lx", CODE(s), (unsigned long)obj_ret, OBJ_U(0), OBJ_U(1), OBJ_U(2))

/* 设第 4 类；给的两个字节照原样 */
static NTS obj_set(HANDLE h, BYTE inherit, BYTE protect, ULONG len)
{
    BYTE v[8] = { 0 };
    v[0] = inherit; v[1] = protect;
    return pNtSetInformationObject(h, OBJ_FLAGS, v, len);
}

/* 设一次，再查第 4 类：设的状态，查到的两个字节 */
static void obj_set_ask(const char *id, HANDLE h, BYTE inherit, BYTE protect, ULONG len)
{
    NTS s = obj_set(h, inherit, protect, len);
    obj_query(h, OBJ_FLAGS, obj_buf, 2, &obj_ret);
    SAY(id, "%08lX inherit=%x protect=%x", CODE(s), obj_buf[0], obj_buf[1]);
}

/* 关掉：保护着的先解开 */
static void obj_close(HANDLE h)
{
    obj_set(h, 0, 0, 2);
    pNtClose(h);
}

static void q_object_query(void)
{
    HANDLE h, weak, gone; NTS s;
    HANDLE bad = (HANDLE)(ULONG_PTR)0x7ffffff0;

    /* 第 4 类：新的、建的时候说了要继承的 */
    h = obj_event(0);
    s = obj_query(h, OBJ_FLAGS, obj_buf, 2, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_new", s);
    gone = obj_event(OBJ_INHERIT_ATTRIBUTE);
    s = obj_query(gone, OBJ_FLAGS, obj_buf, 2, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_created_inheritable", s);
    pNtClose(gone);

    /* 长度：大了、1 个字节、0、不要实际多大；放的地方不能写 */
    s = obj_query(h, OBJ_FLAGS, obj_buf, 8, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_long_buffer", s);
    s = obj_query(h, OBJ_FLAGS, obj_buf, 1, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_short_buffer", s);
    s = obj_query(h, OBJ_FLAGS, obj_buf, 0, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_zero_buffer", s);
    s = obj_query(h, OBJ_FLAGS, obj_buf, 2, NULL); OBJ_FLAGS_SAY("NtQueryObject/flags_null_return_length", s);
    s = obj_query(h, OBJ_FLAGS, (void *)(ULONG_PTR)1, 2, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_bad_buffer", s);

    /* 句柄：没有任何权限的、关掉了的、0、自己这个进程、这条线程 */
    weak = weaker_handle(h, 0);
    if (weak) { s = obj_query(weak, OBJ_FLAGS, obj_buf, 2, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_no_access", s); pNtClose(weak); }
    else SAY("NtQueryObject/flags_no_access", "no_handle");
    gone = obj_event(0); pNtClose(gone);
    s = obj_query(gone, OBJ_FLAGS, obj_buf, 2, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_closed", s);
    s = obj_query(NULL, OBJ_FLAGS, obj_buf, 2, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_null_handle", s);
    s = obj_query((HANDLE)(LONG_PTR)-1, OBJ_FLAGS, obj_buf, 2, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_current_process", s);
    s = obj_query((HANDLE)(LONG_PTR)-2, OBJ_FLAGS, obj_buf, 2, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_current_thread", s);

    /* 第 0 类：什么权限都有的、建的时候说了要继承的、保护着的、只有 SYNCHRONIZE 的另一个句柄（同一个事件就有两个句柄了） */
    s = obj_query(h, OBJ_BASIC, obj_buf, 56, &obj_ret); OBJ_BASIC_SAY("NtQueryObject/basic", s);
    gone = obj_event(OBJ_INHERIT_ATTRIBUTE);
    s = obj_query(gone, OBJ_BASIC, obj_buf, 56, &obj_ret); OBJ_BASIC_SAY("NtQueryObject/basic_inheritable", s);
    pNtClose(gone);
    gone = obj_event(0); obj_set(gone, 0, 1, 2);
    s = obj_query(gone, OBJ_BASIC, obj_buf, 56, &obj_ret); OBJ_BASIC_SAY("NtQueryObject/basic_protected", s);
    obj_close(gone);
    weak = weaker_handle(h, SYNCHRONIZE);
    if (weak) { s = obj_query(weak, OBJ_BASIC, obj_buf, 56, &obj_ret); OBJ_BASIC_SAY("NtQueryObject/basic_second_handle", s); pNtClose(weak); }
    else SAY("NtQueryObject/basic_second_handle", "no_handle");
    s = obj_query(h, OBJ_BASIC, obj_buf, 56, &obj_ret); OBJ_BASIC_SAY("NtQueryObject/basic_after_second_closed", s);

    /* 第 0 类的长度、放的地方 */
    s = obj_query(h, OBJ_BASIC, obj_buf, 55, &obj_ret); OBJ_BASIC_SAY("NtQueryObject/basic_short_buffer", s);
    s = obj_query(h, OBJ_BASIC, obj_buf, 64, &obj_ret); OBJ_BASIC_SAY("NtQueryObject/basic_long_buffer", s);
    s = obj_query(h, OBJ_BASIC, obj_buf, 56, NULL); OBJ_BASIC_SAY("NtQueryObject/basic_null_return_length", s);
    s = obj_query(h, OBJ_BASIC, (void *)(ULONG_PTR)1, 56, &obj_ret); OBJ_BASIC_SAY("NtQueryObject/basic_bad_buffer", s);
    s = obj_query(h, OBJ_BASIC, obj_buf + 2, 56, &obj_ret);
    SAY("NtQueryObject/basic_misaligned_buffer", "%08lX ret=%lx", CODE(s), (unsigned long)obj_ret);

    /* 第 0 类：自己这个进程（有几个句柄指着它不定，不看） */
    s = obj_query((HANDLE)(LONG_PTR)-1, OBJ_BASIC, obj_buf, 56, &obj_ret);
    SAY("NtQueryObject/basic_current_process", "%08lX ret=%lx attributes=%lx access=%lx", CODE(s), (unsigned long)obj_ret, OBJ_U(0), OBJ_U(1));

    /* 不认识的类；几处都错时先说哪个 */
    s = obj_query(h, 99, obj_buf, 64, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/unknown_class", s);
    s = obj_query(bad, 99, obj_buf, 64, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/unknown_class_bad_handle", s);
    s = obj_query(bad, OBJ_FLAGS, obj_buf, 1, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/short_buffer_bad_handle", s);
    s = obj_query(bad, OBJ_FLAGS, (void *)(ULONG_PTR)1, 2, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_bad_buffer_bad_handle", s);
    s = obj_query(bad, OBJ_BASIC, (void *)(ULONG_PTR)1, 56, &obj_ret); OBJ_BASIC_SAY("NtQueryObject/basic_bad_buffer_bad_handle", s);
    s = obj_query(bad, OBJ_BASIC, obj_buf, 55, &obj_ret); OBJ_BASIC_SAY("NtQueryObject/basic_short_buffer_bad_handle", s);

    /* 第 0 类：这条线程；第 4 类：-3（没有文档的伪句柄）、-4（当前令牌，文档「GetCurrentProcessToken」） */
    s = obj_query((HANDLE)(LONG_PTR)-2, OBJ_BASIC, obj_buf, 56, &obj_ret);
    SAY("NtQueryObject/basic_current_thread", "%08lX ret=%lx attributes=%lx access=%lx", CODE(s), (unsigned long)obj_ret, OBJ_U(0), OBJ_U(1));
    s = obj_query((HANDLE)(LONG_PTR)-3, OBJ_FLAGS, obj_buf, 2, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_minus_3", s);
    s = obj_query((HANDLE)(LONG_PTR)-4, OBJ_FLAGS, obj_buf, 2, &obj_ret); OBJ_FLAGS_SAY("NtQueryObject/flags_minus_4", s);
    pNtClose(h);
}

static void q_object_set(void)
{
    HANDLE h, weak, gone; NTS s, closed;
    BYTE basic[56] = { 0 };

    /* 保护：关不掉，解开以后关得掉 */
    h = obj_event(0);
    s = obj_set(h, 0, 1, 2); obj_query(h, OBJ_FLAGS, obj_buf, 2, &obj_ret); closed = pNtClose(h);
    SAY("NtSetInformationObject/protect", "%08lX inherit=%x protect=%x close=%08lX", CODE(s), obj_buf[0], obj_buf[1], CODE(closed));
    s = obj_set(h, 0, 0, 2); closed = pNtClose(h);
    SAY("NtSetInformationObject/unprotect", "%08lX close=%08lX", CODE(s), CODE(closed));

    /* 继承、两个都要、给的不是 0 和 1、都不要 */
    h = obj_event(0);
    obj_set_ask("NtSetInformationObject/inherit", h, 1, 0, 2);
    obj_set_ask("NtSetInformationObject/both", h, 1, 1, 2);
    obj_set_ask("NtSetInformationObject/odd_values", h, 2, 3, 2);
    obj_set_ask("NtSetInformationObject/neither", h, 0, 0, 2);

    /* 长度：1 个字节、大了、0；给的地方不能读 */
    obj_set_ask("NtSetInformationObject/short_buffer", h, 1, 1, 1);
    obj_set(h, 0, 0, 2);
    obj_set_ask("NtSetInformationObject/long_buffer", h, 1, 0, 8);
    obj_set(h, 0, 0, 2);
    obj_set_ask("NtSetInformationObject/zero_buffer", h, 1, 1, 0);
    obj_set(h, 0, 0, 2);
    s = pNtSetInformationObject(h, OBJ_FLAGS, (void *)(ULONG_PTR)1, 2);
    SAY("NtSetInformationObject/bad_buffer", "%08lX", CODE(s));

    /* 句柄：没有任何权限的（设完关掉它，原来的不受影响）、关掉了的、0、自己这个进程、这条线程 */
    weak = weaker_handle(h, 0);
    if (weak) {
        s = obj_set(weak, 0, 1, 2); obj_query(weak, OBJ_FLAGS, obj_buf, 2, &obj_ret);
        SAY("NtSetInformationObject/no_access", "%08lX protect=%x", CODE(s), obj_buf[1]);
        obj_query(h, OBJ_FLAGS, obj_buf, 2, &obj_ret);
        SAY("NtSetInformationObject/other_handle_untouched", "inherit=%x protect=%x", obj_buf[0], obj_buf[1]);
        obj_close(weak);
    } else {
        SAY("NtSetInformationObject/no_access", "no_handle");
        SAY("NtSetInformationObject/other_handle_untouched", "no_handle");
    }
    gone = obj_event(0); pNtClose(gone);
    st("NtSetInformationObject/closed", obj_set(gone, 0, 0, 2));
    st("NtSetInformationObject/null_handle", obj_set(NULL, 0, 0, 2));
    st("NtSetInformationObject/current_process", obj_set((HANDLE)(LONG_PTR)-1, 0, 0, 2));
    st("NtSetInformationObject/current_thread", obj_set((HANDLE)(LONG_PTR)-2, 0, 0, 2));

    /* 别的类：第 0 类不能设，不认识的类 */
    st("NtSetInformationObject/basic_class", pNtSetInformationObject(h, OBJ_BASIC, basic, sizeof(basic)));
    st("NtSetInformationObject/unknown_class", pNtSetInformationObject(h, 99, basic, sizeof(basic)));

    /* 几处都错时先说哪个 */
    st("NtSetInformationObject/short_buffer_bad_handle", obj_set(gone, 0, 0, 1));
    st("NtSetInformationObject/bad_buffer_bad_handle", pNtSetInformationObject(gone, OBJ_FLAGS, (void *)(ULONG_PTR)1, 2));
    st("NtSetInformationObject/unknown_class_bad_handle", pNtSetInformationObject(gone, 99, basic, sizeof(basic)));

    /* 复制句柄时两个标志跟不跟着走：DUPLICATE_SAME_ATTRIBUTES（4）照搬，不然看给的句柄属性（2 是 OBJ_INHERIT） */
    obj_set(h, 1, 1, 2);
    { HANDLE d = NULL; s = pNtDuplicateObject((HANDLE)(LONG_PTR)-1, h, (HANDLE)(LONG_PTR)-1, &d, 0, 0, 2 | 4);
      obj_query(d, OBJ_FLAGS, obj_buf, 2, &obj_ret);
      SAY("NtSetInformationObject/then_duplicate_same_attributes", "%08lX inherit=%x protect=%x", CODE(s), obj_buf[0], obj_buf[1]);
      if (s >= 0) obj_close(d); }
    { HANDLE d = NULL; s = pNtDuplicateObject((HANDLE)(LONG_PTR)-1, h, (HANDLE)(LONG_PTR)-1, &d, 0, 0, 2);
      obj_query(d, OBJ_FLAGS, obj_buf, 2, &obj_ret);
      SAY("NtSetInformationObject/then_duplicate_plain", "%08lX inherit=%x protect=%x", CODE(s), obj_buf[0], obj_buf[1]);
      if (s >= 0) obj_close(d); }
    { HANDLE d = NULL; s = pNtDuplicateObject((HANDLE)(LONG_PTR)-1, h, (HANDLE)(LONG_PTR)-1, &d, 0, OBJ_INHERIT_ATTRIBUTE | 1, 2);
      obj_query(d, OBJ_FLAGS, obj_buf, 2, &obj_ret);
      SAY("NtSetInformationObject/then_duplicate_inherit_attribute", "%08lX inherit=%x protect=%x", CODE(s), obj_buf[0], obj_buf[1]);
      if (s >= 0) obj_close(d); }
    obj_close(h);
}

#undef OBJ_U
#undef OBJ_FLAGS_SAY
#undef OBJ_BASIC_SAY
