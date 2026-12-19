/* SPDX-License-Identifier: MIT
 * 默认区域（里程碑 M1：7-Zip、Python 启动时借来的 ntdll 都问）。文档「ZwQueryDefaultLocale」：要用户的（TRUE）还是系统的，
 * 答一个 LCID。只问，不设（设的是这个用户、这台机器的，不在真机上改）。运行器是英文（美国）：0x409。
 * 放 LCID 的地方不对的问一道。 */

static void q_locale(void)
{
    NTSTATUS (WINAPI *query)(BOOLEAN, ULONG *) = (void *)GetProcAddress(GetModuleHandleW(L"ntdll.dll"), "NtQueryDefaultLocale");
    ULONG lcid;
    NTS s;
    if (!query) {
        SAY("NtQueryDefaultLocale/user", "missing");
        return;
    }
    lcid = 0xa5a5a5a5;
    s = query(TRUE, &lcid);
    SAY("NtQueryDefaultLocale/user", "%08lX lcid=%lx", CODE(s), lcid);
    lcid = 0xa5a5a5a5;
    s = query(FALSE, &lcid);
    SAY("NtQueryDefaultLocale/system", "%08lX lcid=%lx", CODE(s), lcid);
    s = query(TRUE, (ULONG *)1);
    SAY("NtQueryDefaultLocale/bad_pointer", "%08lX", CODE(s));
}
