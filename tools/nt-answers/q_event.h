/* SPDX-License-Identifier: MIT
 * 建事件（NtCreateEvent，ADR 0169）。probe.c 和 single.c 共用，单题和整卷问的一样。
 * 要跑它的人给：pNtCreateEvent、pNtClose、pNtOpenDirectoryObject；从旁边看 event_is_set，准备动作 named_objects、named_section；
 * 名字的拼法借 q_names.h 的 object_name、names_attr。
 * 文档「ZwCreateEvent」：5 个参数（句柄放在哪、权限、OBJECT_ATTRIBUTES、类型、开始时触发没有）；类型见「EVENT_TYPE」
 * （NotificationEvent 0 手动重置、SynchronizationEvent 1 自动重置）；权限见「Synchronization Object Security and Access Rights」
 * （EVENT_ALL_ACCESS 0x1F0003）、「Generic Access Rights」。
 * 自动重置的不看触发没有：等一下就会把它复原。 */

#define EV_ALL 0x1F0003
#define EV_HANDLE_UNTOUCHED ((HANDLE)(ULONG_PTR)0xa5a5a5a5)

/* 建一次：成功时打句柄是不是 4 的倍数，look 时再看触发没有，再关上；失败时打句柄动没动 */
static void event_ask(const char *id, ACCESS_MASK access, OATTR *o, int type, BOOLEAN initial, int look)
{
    HANDLE h = EV_HANDLE_UNTOUCHED; NTS s = pNtCreateEvent(&h, access, o, type, initial);
    int ok = h != EV_HANDLE_UNTOUCHED && h && !((ULONG_PTR)h & 3);
    if (s < 0) { SAY(id, "%08lX handle=%s", CODE(s), h == EV_HANDLE_UNTOUCHED ? "untouched" : h ? "other" : "zero"); return; }
    if (look) SAY(id, "%08lX handle_ok=%d set=%d", CODE(s), ok, event_is_set(h));
    else SAY(id, "%08lX handle_ok=%d", CODE(s), ok);
    pNtClose(h);
}

static void q_event(void)
{
    struct object_name n; OATTR o; HANDLE root = NULL, first = NULL, section; NTS s;

    event_ask("NtCreateEvent/manual", EV_ALL, NULL, 0, 0, 1);
    event_ask("NtCreateEvent/manual_set", EV_ALL, NULL, 0, 1, 1);
    event_ask("NtCreateEvent/initial_two", EV_ALL, NULL, 0, 2, 1);
    event_ask("NtCreateEvent/auto", EV_ALL, NULL, 1, 0, 0);
    event_ask("NtCreateEvent/auto_set", EV_ALL, NULL, 1, 1, 0);
    event_ask("NtCreateEvent/bad_type", EV_ALL, NULL, 2, 0, 0);
    event_ask("NtCreateEvent/bad_type_negative", EV_ALL, NULL, -1, 0, 0);
    event_ask("NtCreateEvent/no_access", 0, NULL, 0, 0, 0);
    event_ask("NtCreateEvent/generic_all", GENERIC_ALL, NULL, 0, 1, 1);
    st("NtCreateEvent/null_handle", pNtCreateEvent(NULL, EV_ALL, NULL, 0, 0));

    /* OBJECT_ATTRIBUTES：没有名字的、长度不对的 */
    names_attr(&o, NULL, NULL);
    event_ask("NtCreateEvent/unnamed_attributes", EV_ALL, &o, 0, 1, 1);
    o.Length = 0;
    event_ask("NtCreateEvent/bad_attributes_length", EV_ALL, &o, 0, 0, 0);

    /* 带名字：会话的 BaseNamedObjects（准备动作，不算题）里建、重名、OBJ_OPENIF 打开原来的（看触发没有照谁的）、
     * 和 section 重名、上一级没有、建在 \KnownDlls 里 */
    names_attr(&o, NULL, object_name(&n, named_objects()));
    if (pNtOpenDirectoryObject(&root, 3, &o)) return;
    section = named_section("KeainieAnswersEventSection");
    names_attr(&o, root, object_name(&n, "KeainieAnswersNewEvent"));
    s = pNtCreateEvent(&first, EV_ALL, &o, 0, 1);
    SAY("NtCreateEvent/named", "%08lX set=%d", CODE(s), s >= 0 && event_is_set(first));
    event_ask("NtCreateEvent/named_again", EV_ALL, &o, 0, 0, 0);
    o.Attributes = OBJ_CASE_INSENSITIVE | OBJ_OPENIF;
    event_ask("NtCreateEvent/named_again_openif", EV_ALL, &o, 0, 0, 1);
    event_ask("NtCreateEvent/named_again_openif_other_type", EV_ALL, &o, 1, 0, 1);
    o.Attributes = OBJ_CASE_INSENSITIVE;
    object_name(&n, "keainieanswersNEWEVENT");
    event_ask("NtCreateEvent/named_other_case", EV_ALL, &o, 0, 0, 0);
    object_name(&n, "KeainieAnswersEventSection");
    event_ask("NtCreateEvent/named_like_section", EV_ALL, &o, 0, 0, 0);
    names_attr(&o, NULL, object_name(&n, "\\KeainieMissing\\x"));
    event_ask("NtCreateEvent/named_missing_parent", EV_ALL, &o, 0, 0, 0);
    object_name(&n, "\\KnownDlls\\KeainieAnswersEvent");
    event_ask("NtCreateEvent/named_in_known_dlls", EV_ALL, &o, 0, 0, 0);
    if (s >= 0) pNtClose(first);
    if (section) pNtClose(section);
    pNtClose(root);
}
