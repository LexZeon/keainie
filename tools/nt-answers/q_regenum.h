/* SPDX-License-Identifier: MIT
 * 注册表列举子键、列举值、查键（第三十八批，ADR 0200）。只在整卷里问（probe.c 的 q_registry 调它），要 pNtEnumerateKey、pNtEnumerateValueKey、
 * pNtQueryKey、pNtCreateKey、pNtOpenKey、pNtSetValueKey、pNtDeleteKey 和 file_time。
 *
 * 程序常用的那几个函数怎么问（Wine 的 kernelbase，读的是 LGPL 源码里的内部接口）：RegEnumKeyExW 用 NtEnumerateKey 的第 1 类，
 * RegEnumValueW 用 NtEnumerateValueKey 的第 1 类，RegQueryInfoKeyW 用 NtQueryKey 的第 2 类；地方不够（80000005）时照「实际要多大」再问一次。
 * 结构照文档「KEY_BASIC_INFORMATION」「KEY_NODE_INFORMATION」「KEY_FULL_INFORMATION」「KEY_NAME_INFORMATION」：
 * - 第 0 类：最后写的时间（8 字节）、序号、名字多长、名字；开头 16 字节；
 * - 第 1 类：时间、序号、类名在哪、类名多长、名字多长、名字，类名跟在后面；开头 24 字节；
 * - 第 2 类：时间、序号、类名在哪、类名多长、子键几个、最长子键名、最长类名、值几个、最长值名、最长数据，类名跟在后面；开头 44 字节；
 * - 第 3 类：名字多长、名字（整条路径）；开头 4 字节。
 * 值的三类和 NtQueryValueKey 一样（ADR 0198）。数都是十六进制；时间只问是不是刚写的（和现在差不到一小时）。 */

#ifndef STATUS_NO_MORE_ENTRIES_TEXT
#define STATUS_NO_MORE_ENTRIES_TEXT "8000001A"
#endif

/* 第 0 类、第 1 类、第 3 类的名字转成字（只有 ASCII），放不下或者不是 ASCII 写 ? */
static void regenum_name(char *out, ULONG size, const BYTE *name, ULONG bytes)
{
    ULONG i, n = bytes / 2;
    if (n >= size) n = size - 1;
    for (i = 0; i < n; i++) { WCHAR c = ((const WCHAR *)name)[i]; out[i] = c > 0 && c < 0x80 ? (char)c : '?'; }
    out[n] = 0;
}

static int regenum_recent(const BYTE *at)
{
    LONGLONG t, now = file_time();
    memcpy(&t, at, 8);
    return t > now - 36000000000LL && t <= now + 36000000000LL;
}

static void q_registry_list(HANDLE k)
{
    static const WCHAR *subkeys[3] = { L"b", L"A", L"c" };
    HANDLE sub[3] = { 0 }, deep = NULL, h; USTR u, cls; OATTR o; ULONG disp, need, i, *f; NTS s; DWORD v = 0x12345678;
    ALIGN8 BYTE buf[512];
    char names[200], *at, text[64];

    /* 子键 b、A、c 依次建（看列举的次序是建的先后还是名字），A 带类名 Kc，A 下面再有一个子键、一个值 */
    for (i = 0; i < 3; i++)
    {
        ustr(&u, subkeys[i]); oattr(&o, k, &u); ustr(&cls, L"Kc");
        if (pNtCreateKey(&sub[i], KEY_ALL_ACCESS, &o, 0, i == 1 ? &cls : NULL, REG_OPTION_VOLATILE, &disp)) goto done;
    }
    ustr(&u, L"deep"); oattr(&o, sub[1], &u);
    if (pNtCreateKey(&deep, KEY_ALL_ACCESS, &o, 0, NULL, REG_OPTION_VOLATILE, &disp)) goto done;
    ustr(&u, L"x"); pNtSetValueKey(sub[1], &u, 0, REG_DWORD, &v, sizeof(v));
    /* 这时 k 上有两个值：v（REG_SZ，空的）、abc（DWORD）；再加一个 B，看值的次序 */
    ustr(&u, L"B"); pNtSetValueKey(k, &u, 0, REG_DWORD, &v, sizeof(v));

    /* 列举子键：一个个往下问，直到不是成功，写名字和最后那个状态 */
    at = names; *at = 0;
    for (i = 0; i < 8; i++)
    {
        need = 0; s = pNtEnumerateKey(k, i, 0, buf, sizeof(buf), &need);
        if (s) break;
        regenum_name(text, sizeof(text), buf + 16, ((ULONG *)buf)[3]);
        at += sprintf(at, "%s%s", i ? "," : "", text);
    }
    SAY("NtEnumerateKey/order", "names=%s end=%08lX", names, (unsigned long)s);

    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtEnumerateKey(k, 0, 0, buf, sizeof(buf), &need); f = (ULONG *)buf;
    regenum_name(text, sizeof(text), buf + 16, f[3]);
    SAY("NtEnumerateKey/basic", "%08lX need=%lx recent=%d title=%lx name_len=%lx name=%s after=%x", (unsigned long)s, need,
        regenum_recent(buf), f[2], f[3], text, buf[16 + (f[3] < 400 ? f[3] : 0)]);
    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtEnumerateKey(k, 0, 1, buf, sizeof(buf), &need); f = (ULONG *)buf;
    regenum_name(text, sizeof(text), buf + 24, f[5]);
    {
        char klass[16] = "";
        if (f[3] < 400 && f[4] < 32) regenum_name(klass, sizeof(klass), buf + f[3], f[4]);
        SAY("NtEnumerateKey/node", "%08lX need=%lx class_offset=%lx class_len=%lx name_len=%lx name=%s class=%s gap=%x", (unsigned long)s, need,
            f[3], f[4], f[5], text, klass, buf[26]);
    }
    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtEnumerateKey(k, 0, 2, buf, sizeof(buf), &need); f = (ULONG *)buf;
    SAY("NtEnumerateKey/full", "%08lX need=%lx class_offset=%lx class_len=%lx subkeys=%lx max_name=%lx max_class=%lx values=%lx max_value_name=%lx max_data=%lx",
        (unsigned long)s, need, f[3], f[4], f[5], f[6], f[7], f[8], f[9], f[10]);
    need = 0x99; s = pNtEnumerateKey(k, 0, 3, buf, sizeof(buf), &need);
    SAY("NtEnumerateKey/name_class", "%08lX need=%lx", (unsigned long)s, need);
    need = 0x99; s = pNtEnumerateKey(k, 0, 0, buf, 16, &need);
    SAY("NtEnumerateKey/basic_header_only", "%08lX need=%lx", (unsigned long)s, need);
    need = 0x99; s = pNtEnumerateKey(k, 0, 0, buf, 15, &need);
    SAY("NtEnumerateKey/basic_short", "%08lX need=%lx", (unsigned long)s, need);
    need = 0x99; s = pNtEnumerateKey(k, 0, 0, buf, 0, &need);
    SAY("NtEnumerateKey/basic_zero", "%08lX need=%lx", (unsigned long)s, need);
    need = 0x99; s = pNtEnumerateKey(k, 0, 1, buf, 25, &need);
    SAY("NtEnumerateKey/node_name_cut", "%08lX need=%lx", (unsigned long)s, need);
    need = 0x99; s = pNtEnumerateKey(k, 3, 0, buf, sizeof(buf), &need);
    SAY("NtEnumerateKey/past_end", "%08lX need=%lx", (unsigned long)s, need);
    need = 0x99; s = pNtEnumerateKey(deep, 0, 0, buf, sizeof(buf), &need);
    SAY("NtEnumerateKey/no_subkeys", "%08lX need=%lx", (unsigned long)s, need);
    st("NtEnumerateKey/bad_class", pNtEnumerateKey(k, 0, 99, buf, sizeof(buf), &need));
    st("NtEnumerateKey/null_need", pNtEnumerateKey(k, 0, 0, buf, sizeof(buf), NULL));
    /* 只有读值的权限，没有列举子键的（文档「Registry Key Security and Access Rights」：KEY_ENUMERATE_SUB_KEYS 是 8，KEY_QUERY_VALUE 是 1） */
    ustr(&u, L""); oattr(&o, k, &u);
    if (!pNtOpenKey(&h, KEY_QUERY_VALUE, &o))
    {
        st("NtEnumerateKey/no_enumerate_access", pNtEnumerateKey(h, 0, 0, buf, sizeof(buf), &need));
        st("NtEnumerateValueKey/query_access_only", pNtEnumerateValueKey(h, 0, 0, buf, sizeof(buf), &need));
        pNtClose(h);
    }
    if (!pNtOpenKey(&h, KEY_ENUMERATE_SUB_KEYS, &o))
    {
        st("NtEnumerateValueKey/no_query_access", pNtEnumerateValueKey(h, 0, 0, buf, sizeof(buf), &need));
        st("NtQueryKey/enumerate_access_only", pNtQueryKey(h, 2, buf, sizeof(buf), &need));
        pNtClose(h);
    }
    if (!pNtOpenKey(&h, KEY_SET_VALUE, &o))
    {
        need = 0x99; s = pNtQueryKey(h, 0, buf, sizeof(buf), &need);
        SAY("NtQueryKey/set_access_only_basic", "%08lX need=%lx", (unsigned long)s, need);
        /* 实际要多长里有这台机器的 SID，只问是不是 4 加名字多长 */
        need = 0x99; s = pNtQueryKey(h, 3, buf, sizeof(buf), &need);
        SAY("NtQueryKey/set_access_only_name", "%08lX need_is_4_plus_len=%d", (unsigned long)s, !s && need == 4 + ((ULONG *)buf)[0]);
        /* 第 4～8 类要什么权限 */
        at = names; *at = 0;
        for (i = 4; i <= 8; i++)
        {
            s = pNtQueryKey(h, i, buf, sizeof(buf), &need);
            at += sprintf(at, "%s%lu:%lX", i > 4 ? " " : "", (unsigned long)i, (unsigned long)s);
        }
        SAY("NtQueryKey/set_access_only_other_classes", "%s", names);
        pNtClose(h);
    }

    /* 列举值 */
    at = names; *at = 0;
    for (i = 0; i < 8; i++)
    {
        need = 0; s = pNtEnumerateValueKey(k, i, 0, buf, sizeof(buf), &need);
        if (s) break;
        regenum_name(text, sizeof(text), buf + 12, ((ULONG *)buf)[2]);
        at += sprintf(at, "%s%s", i ? "," : "", text);
    }
    SAY("NtEnumerateValueKey/order", "names=%s end=%08lX", names, (unsigned long)s);
    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtEnumerateValueKey(sub[1], 0, 0, buf, sizeof(buf), &need); f = (ULONG *)buf;
    regenum_name(text, sizeof(text), buf + 12, f[2]);
    SAY("NtEnumerateValueKey/basic", "%08lX need=%lx type=%lx name_len=%lx name=%s", (unsigned long)s, need, f[1], f[2], text);
    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtEnumerateValueKey(sub[1], 0, 1, buf, sizeof(buf), &need); f = (ULONG *)buf;
    SAY("NtEnumerateValueKey/full", "%08lX need=%lx type=%lx data_offset=%lx data_len=%lx name_len=%lx data=%lx", (unsigned long)s, need,
        f[1], f[2], f[3], f[4], f[2] < 500 ? *(ULONG *)(buf + f[2]) : 0UL);
    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtEnumerateValueKey(sub[1], 0, 2, buf, sizeof(buf), &need); f = (ULONG *)buf;
    SAY("NtEnumerateValueKey/partial", "%08lX need=%lx type=%lx len=%lx data=%lx", (unsigned long)s, need, f[1], f[2], f[3]);
    need = 0x99; s = pNtEnumerateValueKey(sub[1], 0, 1, buf, 20, &need);
    SAY("NtEnumerateValueKey/full_header_only", "%08lX need=%lx", (unsigned long)s, need);
    need = 0x99; s = pNtEnumerateValueKey(sub[1], 0, 1, buf, 19, &need);
    SAY("NtEnumerateValueKey/full_short", "%08lX need=%lx", (unsigned long)s, need);
    need = 0x99; s = pNtEnumerateValueKey(sub[1], 1, 1, buf, sizeof(buf), &need);
    SAY("NtEnumerateValueKey/past_end", "%08lX need=%lx", (unsigned long)s, need);
    need = 0x99; s = pNtEnumerateValueKey(deep, 0, 1, buf, sizeof(buf), &need);
    SAY("NtEnumerateValueKey/no_values", "%08lX need=%lx", (unsigned long)s, need);
    st("NtEnumerateValueKey/bad_class", pNtEnumerateValueKey(sub[1], 0, 99, buf, sizeof(buf), &need));

    /* 查键自己 */
    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtQueryKey(k, 0, buf, sizeof(buf), &need); f = (ULONG *)buf;
    regenum_name(text, sizeof(text), buf + 16, f[3]);
    SAY("NtQueryKey/basic", "%08lX need=%lx recent=%d name_len=%lx name=%s", (unsigned long)s, need, regenum_recent(buf), f[3], text);
    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtQueryKey(sub[1], 1, buf, sizeof(buf), &need); f = (ULONG *)buf;
    {
        char klass[16] = "";
        regenum_name(text, sizeof(text), buf + 24, f[5]);
        if (f[3] < 400 && f[4] < 32) regenum_name(klass, sizeof(klass), buf + f[3], f[4]);
        SAY("NtQueryKey/node", "%08lX need=%lx class_offset=%lx class_len=%lx name_len=%lx name=%s class=%s", (unsigned long)s, need, f[3], f[4], f[5], text, klass);
    }
    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtQueryKey(k, 2, buf, sizeof(buf), &need); f = (ULONG *)buf;
    SAY("NtQueryKey/full", "%08lX need=%lx recent=%d class_offset=%lx class_len=%lx subkeys=%lx max_name=%lx max_class=%lx values=%lx max_value_name=%lx max_data=%lx after=%x",
        (unsigned long)s, need, regenum_recent(buf), f[3], f[4], f[5], f[6], f[7], f[8], f[9], f[10], buf[44]);
    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtQueryKey(sub[1], 2, buf, sizeof(buf), &need); f = (ULONG *)buf;
    {
        char klass[16] = "";
        if (f[3] < 400 && f[4] < 32) regenum_name(klass, sizeof(klass), buf + f[3], f[4]);
        SAY("NtQueryKey/full_with_class", "%08lX need=%lx class_offset=%lx class_len=%lx class=%s subkeys=%lx max_name=%lx values=%lx max_value_name=%lx max_data=%lx",
            (unsigned long)s, need, f[3], f[4], klass, f[5], f[6], f[8], f[9], f[10]);
    }
    /* 第 3 类是整条路径：\REGISTRY\USER\<SID>\…\KeainieAnswers。SID 看机器，只问开头和 SID 后面那一截 */
    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtQueryKey(k, 3, buf, sizeof(buf), &need); f = (ULONG *)buf;
    {
        char path[256], *rest;
        static const char head[] = "\\REGISTRY\\USER\\S-1-5-";
        regenum_name(path, sizeof(path), buf + 4, f[0]);
        rest = strncmp(path, head, sizeof(head) - 1) ? NULL : strchr(path + sizeof(head) - 1, '\\');
        SAY("NtQueryKey/name", "%08lX need_is_4_plus_len=%d head=%d after_sid=%s", (unsigned long)s, need == 4 + f[0],
            !strncmp(path, head, sizeof(head) - 1), rest ? rest : "-");
    }
    need = 0x99; s = pNtQueryKey(k, 0, buf, 16, &need);
    SAY("NtQueryKey/basic_header_only", "%08lX need=%lx", (unsigned long)s, need);
    need = 0x99; s = pNtQueryKey(k, 2, buf, 43, &need);
    SAY("NtQueryKey/full_short", "%08lX need=%lx", (unsigned long)s, need);
    need = 0x99; s = pNtQueryKey(sub[1], 2, buf, 44, &need);
    SAY("NtQueryKey/full_class_cut", "%08lX need=%lx", (unsigned long)s, need);
    need = 0x99; s = pNtQueryKey(k, 3, buf, 4, &need);
    SAY("NtQueryKey/name_header_only", "%08lX need_is_more=%d", (unsigned long)s, need > 4 && need != 0x99);
    st("NtQueryKey/bad_class", pNtQueryKey(k, 99, buf, sizeof(buf), &need));
    st("NtQueryKey/null_need", pNtQueryKey(k, 0, buf, sizeof(buf), NULL));
    /* 别的类有没有：4～9，写状态和要多大 */
    at = names; *at = 0;
    for (i = 4; i <= 9; i++)
    {
        need = 0x99; s = pNtQueryKey(k, i, buf, sizeof(buf), &need);
        at += sprintf(at, "%s%lu:%lX/%lx", i > 4 ? " " : "", (unsigned long)i, (unsigned long)s, need);
    }
    SAY("NtQueryKey/other_classes", "%s", names);
    /* 第 4 类照文档「KEY_CACHED_INFORMATION」：时间、序号、子键几个、最长子键名、值几个、最长值名、最长数据、名字多长；后面几个字节写不写 */
    memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtQueryKey(k, 4, buf, sizeof(buf), &need); f = (ULONG *)buf;
    SAY("NtQueryKey/cached", "%08lX need=%lx recent=%d title=%lx subkeys=%lx max_name=%lx values=%lx max_value_name=%lx max_data=%lx name_len=%lx tail=%lx after=%x",
        (unsigned long)s, need, regenum_recent(buf), f[2], f[3], f[4], f[5], f[6], f[7], f[8], f[9], buf[40]);
    /* 第 5～8 类：文档只说是系统用的，内容逐字节写出来（十六进制），看后面写没写 */
    for (i = 5; i <= 8; i++)
    {
        static const char *ids[4] = { "NtQueryKey/class_5", "NtQueryKey/class_6", "NtQueryKey/class_7", "NtQueryKey/class_8" };
        ULONG j;
        memset(buf, 0x99, sizeof(buf)); need = 0; s = pNtQueryKey(k, i, buf, sizeof(buf), &need);
        at = names; *at = 0;
        for (j = 0; j < need + 2 && j < 16; j++) at += sprintf(at, "%02x", buf[j]);
        SAY(ids[i - 5], "%08lX need=%lx bytes=%s", (unsigned long)s, need, names);
    }
    /* 列举子键时第 4～8 类认不认 */
    at = names; *at = 0;
    for (i = 4; i <= 8; i++)
    {
        need = 0x99; s = pNtEnumerateKey(k, 0, i, buf, sizeof(buf), &need);
        at += sprintf(at, "%s%lu:%lX/%lx", i > 4 ? " " : "", (unsigned long)i, (unsigned long)s, need);
    }
    SAY("NtEnumerateKey/other_classes", "%s", names);

done:
    if (deep) { pNtDeleteKey(deep); pNtClose(deep); }
    for (i = 0; i < 3; i++) if (sub[i]) { pNtDeleteKey(sub[i]); pNtClose(sub[i]); }
}
