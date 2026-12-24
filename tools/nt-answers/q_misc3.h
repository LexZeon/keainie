/* SPDX-License-Identifier: MIT
 * 零碎的一批：注册表落盘、一次读几个值，电源，界面语言，要特权的那些（关机、加驱动、改时间、换注册表文件……）没有特权时怎么答。只放整卷，只问 64 位。
 * 依据（文档名）：「RegFlushKey」「RegQueryMultipleValuesW」「RegLoadKeyW」「RegSaveKeyW」「RegRestoreKeyW」「RegReplaceKeyW」「CallNtPowerInformation」「POWER_INFORMATION_LEVEL」
 * 「GetSystemPowerStatus」「GetPwrCapabilities」「GetUserDefaultUILanguage」「SetSystemTime」「GetFirmwareEnvironmentVariableW」「ExitWindowsEx」、winternl.h 的 NtQueryMultipleValueKey、
 * wdm.h 的 ZwSetInformationKey、ZwFlushKey。没有公开文档的参数次序参照 Wine 的 include/winternl.h（LGPL，只取接口）；怎么答以真 Windows 为准。
 * 要特权的都先换上一个一样特权都没有的令牌（文档「CreateRestrictedToken」的 DISABLE_MAX_PRIVILEGE）再问，换不上就不问。 */
#define MI_LIST(X) \
 X(NtFlushKey, (HANDLE)) X(NtQueryMultipleValueKey, (HANDLE, void *, ULONG, void *, ULONG *, ULONG *)) X(NtSetInformationKey, (HANDLE, int, void *, ULONG)) X(NtQueryKey, (HANDLE, int, void *, ULONG, ULONG *)) \
 X(NtLoadKey, (OATTR *, OATTR *)) X(NtSaveKey, (HANDLE, HANDLE)) X(NtRestoreKey, (HANDLE, HANDLE, ULONG)) X(NtReplaceKey, (OATTR *, HANDLE, OATTR *)) X(NtUnloadKey, (OATTR *)) \
 X(NtPowerInformation, (int, void *, ULONG, void *, ULONG)) X(NtInitiatePowerAction, (int, int, ULONG, BOOLEAN)) X(NtShutdownSystem, (int)) X(NtQueryDefaultUILanguage, (LANGID *)) X(NtSetDefaultUILanguage, (LANGID)) \
 X(NtSetSystemTime, (LARGE_INTEGER *, LARGE_INTEGER *)) X(NtSetDebugFilterState, (ULONG, ULONG, BOOLEAN)) X(NtSetIntervalProfile, (ULONG, int)) X(NtSystemDebugControl, (int, void *, ULONG, void *, ULONG, ULONG *)) \
 X(NtLoadDriver, (USTR *)) X(NtUnloadDriver, (USTR *)) X(NtCreatePagingFile, (USTR *, LARGE_INTEGER *, LARGE_INTEGER *, LARGE_INTEGER *)) X(NtDisplayString, (USTR *)) X(NtQuerySystemEnvironmentValue, (USTR *, WCHAR *, ULONG, ULONG *)) \
 X(NtQuerySystemEnvironmentValueEx, (USTR *, GUID *, void *, ULONG *, ULONG *)) X(NtQueryLicenseValue, (USTR *, ULONG *, void *, ULONG, ULONG *)) X(NtConvertBetweenAuxiliaryCounterAndPerformanceCounter, (ULONG, ULONG64 *, ULONG64 *, ULONG64 *)) \
 X(NtSetEventBoostPriority, (HANDLE)) X(NtRegisterThreadTerminatePort, (HANDLE)) X(NtClose, (HANDLE))
#define X(n, a) static NTS (NTAPI *mi_##n) a;
MI_LIST(X)
#undef X
static ULONG (NTAPI *mi_NtGetTickCount)(void);
static int mi_get(void)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll"); int all = 1;
#define X(n, a) mi_##n = (void *)GetProcAddress(nt, #n); if (!mi_##n) { fprintf(stderr, "没有 %s\n", #n); all = 0; }
    MI_LIST(X)
#undef X
    mi_NtGetTickCount = (void *)GetProcAddress(nt, "NtGetTickCount");
    return all;
}
static USTR mi_str(const WCHAR *s) { USTR u; u.Buffer = (WCHAR *)s; u.Length = (USHORT)(2 * wcslen(s)); u.MaximumLength = u.Length + 2; return u; }
static OATTR mi_oa(USTR *name, HANDLE root) { OATTR o; memset(&o, 0, sizeof(o)); o.Length = sizeof(o); o.RootDirectory = root; o.ObjectName = name; o.Attributes = OBJ_CASE_INSENSITIVE; return o; }
static void mi_registry(void)
{
    HKEY k = NULL, ro = NULL; NTS s; ULONG need, length; BYTE buf[256]; const WCHAR *path = L"Software\\kn_q_misc3";
    if (RegCreateKeyExW(HKEY_CURRENT_USER, path, 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &k, NULL)) return;
    RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_QUERY_VALUE, &ro);
    SAY("NtFlushKey/key", "%08lX", CODE(mi_NtFlushKey(k))); SAY("NtFlushKey/read_only", "%08lX", CODE(mi_NtFlushKey(ro))); SAY("NtFlushKey/zero", "%08lX", CODE(mi_NtFlushKey(NULL))); SAY("NtFlushKey/bad", "%08lX", CODE(mi_NtFlushKey((HANDLE)0xabc4)));
    { HANDLE e = CreateEventW(NULL, 0, 0, NULL); SAY("NtFlushKey/event", "%08lX", CODE(mi_NtFlushKey(e))); CloseHandle(e); }
    { HANDLE d = NULL; DuplicateHandle(CUR, k, CUR, &d, READ_CONTROL, 0, 0); SAY("NtFlushKey/no_access", "%08lX", CODE(mi_NtFlushKey(d))); CloseHandle(d); }
    { DWORD dw = 0x11223344; RegSetValueExW(k, L"one", 0, REG_DWORD, (BYTE *)&dw, 4); RegSetValueExW(k, L"two", 0, REG_SZ, (BYTE *)L"abc", 8); RegSetValueExW(k, L"odd", 0, REG_BINARY, (BYTE *)"xyzw5", 5); }
    /* KEY_VALUE_ENTRY（winternl.h）：名字、多大、在哪、种类 */
    { struct { USTR *name; ULONG size, at, type; } v[3]; USTR n[3]; n[0] = mi_str(L"odd"); n[1] = mi_str(L"ONE"); n[2] = mi_str(L"two");
      static const struct { const char *id; ULONG count, room; int null; } each[] = { { "all", 3, 256, 0 }, { "short", 3, 8, 0 }, { "none", 0, 256, 0 }, { "exact", 3, 20, 0 }, { "no_need", 3, 256, 1 }, { "short_no_need", 3, 8, 1 }, { "zero_room", 3, 0, 0 } };
      for (int i = 0; i < 7; i++) { for (int j = 0; j < 3; j++) { v[j].name = &n[j]; v[j].size = v[j].at = v[j].type = 0xa5; } memset(buf, 0xa5, sizeof(buf)); length = each[i].room; need = 0xa5; s = mi_NtQueryMultipleValueKey(k, v, each[i].count, buf, &length, each[i].null ? NULL : &need); char id[80]; snprintf(id, sizeof(id), "NtQueryMultipleValueKey/%s", each[i].id);
        printf("%s\t%08lX length=%lx need=%lx", id, CODE(s), (unsigned long)length, (unsigned long)need); /* 放不下的那几条，真 Windows 交回来的是没填的内存，每次不一样：不看 */ for (int j = 0; j < 3; j++) { if (s && (j || !length)) printf(" -"); else printf(" %lx,%lx,%lx", (unsigned long)v[j].size, (unsigned long)v[j].at, (unsigned long)v[j].type); } printf(" "); for (int j = 0; j < 24; j++) printf("%02x", buf[j]); printf("\n"); fflush(stdout); }
      USTR no = mi_str(L"missing"); v[1].name = &no; length = 256; need = 0xa5; s = mi_NtQueryMultipleValueKey(k, v, 3, buf, &length, &need); SAY("NtQueryMultipleValueKey/missing", "%08lX length=%lx need=%lx", CODE(s), (unsigned long)length, (unsigned long)need);
      v[1].name = &n[1]; length = 256; SAY("NtQueryMultipleValueKey/bad", "%08lX", CODE(mi_NtQueryMultipleValueKey((HANDLE)0xabc4, v, 3, buf, &length, &need))); SAY("NtQueryMultipleValueKey/null_entries", "%08lX", CODE(mi_NtQueryMultipleValueKey(k, NULL, 1, buf, &length, &need))); SAY("NtQueryMultipleValueKey/null_length", "%08lX", CODE(mi_NtQueryMultipleValueKey(k, v, 3, buf, NULL, &need)));
      HANDLE d = NULL; DuplicateHandle(CUR, k, CUR, &d, READ_CONTROL, 0, 0); SAY("NtQueryMultipleValueKey/no_access", "%08lX", CODE(mi_NtQueryMultipleValueKey(d, v, 3, buf, &length, &need))); CloseHandle(d); }
    /* 改键自己的：0 最后写的时候、1 32 位的标志、2 控制标志、3 虚拟化、4 调试、5 句柄的记号 */
    { LARGE_INTEGER t; ULONG v[4] = { 0 }; char id[80]; t.QuadPart = 0x01d0000000000000LL; for (int c = 0; c < 8; c++) { void *p = c == 0 ? (void *)&t : (void *)v; ULONG n = c == 0 ? 8 : 4; NTS a = mi_NtSetInformationKey(k, c, p, n), b = mi_NtSetInformationKey(k, c, p, n - 1), d = mi_NtSetInformationKey(k, c, p, n + 1), e = mi_NtSetInformationKey(ro, c, p, n); snprintf(id, sizeof(id), "NtSetInformationKey/class_%d", c); SAY(id, "%08lX short=%08lX long=%08lX read_only=%08lX", CODE(a), CODE(b), CODE(d), CODE(e)); }
      SAY("NtSetInformationKey/bad", "%08lX", CODE(mi_NtSetInformationKey((HANDLE)0xabc4, 0, &t, 8))); SAY("NtSetInformationKey/null", "%08lX", CODE(mi_NtSetInformationKey(k, 0, NULL, 8))); mi_NtSetInformationKey(k, 0, &t, 8); s = mi_NtQueryKey(k, 0, buf, sizeof(buf), &need); SAY("NtSetInformationKey/time_now", "%08lX %d", CODE(s), *(LONG64 *)buf == t.QuadPart); }
    if (ro) RegCloseKey(ro); RegCloseKey(k); RegDeleteKeyW(HKEY_CURRENT_USER, path);
}
static void mi_power(void)
{
    static const struct { int level; ULONG size; const char *name; } each[] = { { 0, 232, "policy_ac" }, { 1, 232, "policy_dc" }, { 4, 76, "capabilities" }, { 5, 32, "battery" }, { 8, 232, "policy_now" }, { 9, 24, "administrator" }, { 12, 16, "information" }, { 14, 8, "last_wake" }, { 15, 8, "last_sleep" }, { 16, 4, "execution" }, { 18, 32, "processor_ac" }, { 19, 32, "processor_dc" }, { 22, 32, "processor_now" }, { 11, 0, "processors" } };
    BYTE *b = calloc(1, 0x10000); SYSTEM_INFO si; char id[80]; GetSystemInfo(&si);
    for (int i = 0; i < 14; i++) { ULONG n = each[i].size ? each[i].size : 24 * si.dwNumberOfProcessors; NTS zero, small, exact, large, in; ULONG wrote = 0;
        zero = mi_NtPowerInformation(each[i].level, NULL, 0, NULL, 0); small = mi_NtPowerInformation(each[i].level, NULL, 0, b, n - 1); large = mi_NtPowerInformation(each[i].level, NULL, 0, b, n + 8); in = mi_NtPowerInformation(each[i].level, b, 1, b, n); memset(b, 0xa5, n + 64); exact = mi_NtPowerInformation(each[i].level, NULL, 0, b, n); for (ULONG j = 0; j < n + 64; j++) if (b[j] != 0xa5) wrote = j + 1;
        snprintf(id, sizeof(id), "NtPowerInformation/%s", each[i].name); SAY(id, "zero=%08lX small=%08lX exact=%08lX large=%08lX in=%08lX in_range=%d", CODE(zero), CODE(small), CODE(exact), CODE(large), CODE(in), wrote <= n);
        snprintf(id, sizeof(id), "info_power_%s", each[i].name); printf("%s\t", id); for (ULONG j = 0; j < n && j < 232; j++) printf("%02x", b[j]); printf("\n"); fflush(stdout); }
    { SYSTEM_BATTERY_STATE *s = (void *)b; memset(b, 0xa5, 64); mi_NtPowerInformation(5, NULL, 0, b, 32); SAY("info_battery", "ac=%d present=%d charging=%d discharging=%d max=%lx remaining=%lx rate=%lx time=%lx alert=%lx,%lx", s->AcOnLine, s->BatteryPresent, s->Charging, s->Discharging, (long)s->MaxCapacity, (long)s->RemainingCapacity, (long)s->Rate, (long)s->EstimatedTime, (long)s->DefaultAlert1, (long)s->DefaultAlert2);
      SYSTEM_POWER_STATUS p; memset(&p, 0xa5, sizeof(p)); BOOL ok = GetSystemPowerStatus(&p); SAY("info_power_status", "%d ac=%d flag=%x percent=%d saver=%d life=%lx full=%lx", ok, p.ACLineStatus, p.BatteryFlag, p.BatteryLifePercent, p.SystemStatusFlag, p.BatteryLifeTime, p.BatteryFullLifeTime); }
    { ULONG v = 0xa5; SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED); mi_NtPowerInformation(16, NULL, 0, &v, 4); ULONG w = 0xa5; SetThreadExecutionState(ES_CONTINUOUS); mi_NtPowerInformation(16, NULL, 0, &w, 4); SAY("NtPowerInformation/execution_asked", "%d", (v & 1) != 0); SAY("info_execution", "%lx %lx", (unsigned long)v, (unsigned long)w); }
    { ULONG v = 1; SAY("NtPowerInformation/level_far", "%08lX", CODE(mi_NtPowerInformation(1000, NULL, 0, b, 64))); SAY("NtPowerInformation/level_minus", "%08lX", CODE(mi_NtPowerInformation(-1, NULL, 0, b, 64))); SAY("NtPowerInformation/null_out", "%08lX", CODE(mi_NtPowerInformation(5, NULL, 0, NULL, 32))); SAY("NtPowerInformation/bad_out", "%08lX", CODE(mi_NtPowerInformation(5, NULL, 0, (void *)0x10, 32))); SAY("NtPowerInformation/null_in", "%08lX", CODE(mi_NtPowerInformation(5, NULL, 4, b, 32))); (void)v; }
    free(b);
}
static void mi_languages(void)
{
    LANGID l = 0xa5a5; NTS s = mi_NtQueryDefaultUILanguage(&l); SAY("NtQueryDefaultUILanguage/query", "%08lX same=%d", CODE(s), l == GetUserDefaultUILanguage()); SAY("NtQueryDefaultUILanguage/null", "%08lX", CODE(mi_NtQueryDefaultUILanguage(NULL))); SAY("NtSetDefaultUILanguage/bad", "%08lX", CODE(mi_NtSetDefaultUILanguage(0xfffe)));
    if (mi_NtGetTickCount) { ULONG a = GetTickCount(), b = mi_NtGetTickCount(); SAY("NtGetTickCount/near", "%d", b - a < 200); }
    { ULONG64 f = 1000, t = 0xa5, e = 0xa5; s = mi_NtConvertBetweenAuxiliaryCounterAndPerformanceCounter(0, &f, &t, &e); SAY("info_auxiliary", "%08lX %llx %llx", CODE(s), t, e); s = mi_NtConvertBetweenAuxiliaryCounterAndPerformanceCounter(1, &f, &t, &e); SAY("info_auxiliary_back", "%08lX %llx %llx", CODE(s), t, e); }
    { USTR n = mi_str(L"kn-q-no-such-value"), empty = mi_str(L""); ULONG type = 0xa5, need = 0xa5, v = 0; s = mi_NtQueryLicenseValue(&n, &type, &v, 4, &need); SAY("NtQueryLicenseValue/missing", "%08lX type=%lx need=%lx", CODE(s), (unsigned long)type, (unsigned long)need); SAY("NtQueryLicenseValue/null_name", "%08lX", CODE(mi_NtQueryLicenseValue(NULL, &type, &v, 4, &need))); SAY("NtQueryLicenseValue/empty", "%08lX", CODE(mi_NtQueryLicenseValue(&empty, &type, &v, 4, &need))); SAY("NtQueryLicenseValue/null_need", "%08lX", CODE(mi_NtQueryLicenseValue(&n, &type, &v, 4, NULL))); }
}
static void mi_privileged(void)
{
    HANDLE t, lua = NULL, h; NTS s; USTR n = mi_str(L"\\Registry\\Machine\\kn_q_no_such"), f = mi_str(L"\\??\\C:\\kn_q_no_such.dat"); OATTR ko = mi_oa(&n, NULL), fo = mi_oa(&f, NULL); BYTE b[64]; ULONG r = 0xa5; HKEY k = NULL; TOKEN_PRIVILEGES *p = (void *)b; WCHAR tmp[MAX_PATH], path[MAX_PATH];
    if (!OpenProcessToken(CUR, TOKEN_ALL_ACCESS, &t)) return;
    if (!CreateRestrictedToken(t, DISABLE_MAX_PRIVILEGE, 0, NULL, 0, NULL, 0, NULL, &lua) || !ImpersonateLoggedOnUser(lua)) { SAY("privileged", "换不上"); return; }
    /* 真换上了、一样特权都没有（最多剩 SeChangeNotifyPrivilege），才往下 */
    { HANDLE w = NULL; if (!OpenThreadToken(CURT, TOKEN_QUERY, TRUE, &w) || !GetTokenInformation(w, TokenPrivileges, b, sizeof(b), &r) || p->PrivilegeCount > 1) { SAY("privileged", "还有特权"); RevertToSelf(); return; } CloseHandle(w); }
    GetTempPathW(MAX_PATH, tmp); swprintf(path, MAX_PATH, L"%lskn_q_misc3.tmp", tmp); h = CreateFileW(path, GENERIC_READ | GENERIC_WRITE | DELETE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL);
    RegOpenKeyExW(HKEY_CURRENT_USER, L"Software", 0, KEY_READ, &k);
    SAY("NtLoadKey/no_privilege", "%08lX", CODE(mi_NtLoadKey(&ko, &fo))); SAY("NtLoadKey/null", "%08lX", CODE(mi_NtLoadKey(NULL, NULL))); SAY("NtUnloadKey/no_privilege", "%08lX", CODE(mi_NtUnloadKey(&ko))); SAY("NtUnloadKey/null", "%08lX", CODE(mi_NtUnloadKey(NULL)));
    SAY("NtSaveKey/no_privilege", "%08lX", CODE(mi_NtSaveKey(k, h))); SAY("NtSaveKey/bad", "%08lX", CODE(mi_NtSaveKey((HANDLE)0xabc4, h))); SAY("NtRestoreKey/no_privilege", "%08lX", CODE(mi_NtRestoreKey(k, h, 0))); SAY("NtRestoreKey/bad", "%08lX", CODE(mi_NtRestoreKey((HANDLE)0xabc4, h, 0))); SAY("NtReplaceKey/no_privilege", "%08lX", CODE(mi_NtReplaceKey(&fo, k, &fo))); SAY("NtReplaceKey/null", "%08lX", CODE(mi_NtReplaceKey(NULL, k, NULL)));
    SAY("NtShutdownSystem/no_privilege", "%08lX", CODE(mi_NtShutdownSystem(1))); SAY("NtShutdownSystem/bad", "%08lX", CODE(mi_NtShutdownSystem(77))); SAY("NtInitiatePowerAction/no_privilege", "%08lX", CODE(mi_NtInitiatePowerAction(2, 4, 0, 1))); SAY("NtInitiatePowerAction/bad", "%08lX", CODE(mi_NtInitiatePowerAction(77, 4, 0, 1))); SAY("NtInitiatePowerAction/none", "%08lX", CODE(mi_NtInitiatePowerAction(0, 4, 0, 1)));
    { LARGE_INTEGER now, old; old.QuadPart = 0xa5; GetSystemTimeAsFileTime((FILETIME *)&now); s = mi_NtSetSystemTime(&now, &old); SAY("NtSetSystemTime/no_privilege", "%08lX old=%d", CODE(s), old.QuadPart != 0xa5); s = mi_NtSetSystemTime(NULL, NULL); SAY("NtSetSystemTime/null_both", "%08lX", CODE(s)); s = mi_NtSetSystemTime((LARGE_INTEGER *)0x10, NULL); SAY("NtSetSystemTime/bad_new", "%08lX", CODE(s)); }
    SAY("NtSetDebugFilterState/no_privilege", "%08lX", CODE(mi_NtSetDebugFilterState(0, 0, 1))); SAY("NtSetDebugFilterState/far", "%08lX", CODE(mi_NtSetDebugFilterState(0xfffff, 0, 1)));
    SAY("NtSetIntervalProfile/no_privilege", "%08lX", CODE(mi_NtSetIntervalProfile(10000, 0))); SAY("NtSetIntervalProfile/zero", "%08lX", CODE(mi_NtSetIntervalProfile(0, 0))); SAY("NtSetIntervalProfile/source_far", "%08lX", CODE(mi_NtSetIntervalProfile(10000, 999)));
    for (int c = 0; c < 40; c += c < 2 ? 1 : 5) { char id[60]; snprintf(id, sizeof(id), "NtSystemDebugControl/command_%d", c); SAY(id, "%08lX", CODE(mi_NtSystemDebugControl(c, NULL, 0, NULL, 0, &r))); }
    SAY("NtLoadDriver/no_privilege", "%08lX", CODE(mi_NtLoadDriver(&n))); SAY("NtLoadDriver/null", "%08lX", CODE(mi_NtLoadDriver(NULL))); SAY("NtUnloadDriver/no_privilege", "%08lX", CODE(mi_NtUnloadDriver(&n))); SAY("NtUnloadDriver/null", "%08lX", CODE(mi_NtUnloadDriver(NULL)));
    { LARGE_INTEGER lo, hi; lo.QuadPart = 0x1000000; hi.QuadPart = 0x2000000; SAY("NtCreatePagingFile/no_privilege", "%08lX", CODE(mi_NtCreatePagingFile(&f, &lo, &hi, NULL))); SAY("NtCreatePagingFile/null", "%08lX", CODE(mi_NtCreatePagingFile(NULL, NULL, NULL, NULL))); }
    { USTR m = mi_str(L"kn"); SAY("NtDisplayString/no_privilege", "%08lX", CODE(mi_NtDisplayString(&m))); SAY("NtDisplayString/null", "%08lX", CODE(mi_NtDisplayString(NULL))); }
    { USTR v = mi_str(L"SecureBoot"); GUID g = { 0x8be4df61, 0x93ca, 0x11d2, { 0xaa, 0x0d, 0x00, 0xe0, 0x98, 0x03, 0x2b, 0x8c } }; WCHAR w[32]; ULONG len = 4, attr = 0xa5; r = 0xa5; SAY("NtQuerySystemEnvironmentValue/no_privilege", "%08lX", CODE(mi_NtQuerySystemEnvironmentValue(&v, w, sizeof(w), &r))); SAY("NtQuerySystemEnvironmentValueEx/no_privilege", "%08lX len=%lx", CODE(mi_NtQuerySystemEnvironmentValueEx(&v, &g, w, &len, &attr)), (unsigned long)len); SAY("NtQuerySystemEnvironmentValueEx/null", "%08lX", CODE(mi_NtQuerySystemEnvironmentValueEx(NULL, NULL, NULL, NULL, NULL)));
      SetLastError(0); DWORD got = GetFirmwareEnvironmentVariableW(L"", L"{00000000-0000-0000-0000-000000000000}", w, sizeof(w)); /* 借来的 kernelbase 自己答 1，不往下叫 */ SAY("info_firmware_probe", "%lu error=%lu", got, GetLastError()); }
    { HANDLE e = CreateEventW(NULL, 0, 0, NULL); s = mi_NtSetEventBoostPriority(e); DWORD w = WaitForSingleObject(e, 0); SAY("NtSetEventBoostPriority/event", "%08lX set=%lu", CODE(s), w); SAY("NtSetEventBoostPriority/bad", "%08lX", CODE(mi_NtSetEventBoostPriority((HANDLE)0xabc4))); HANDLE d = NULL; DuplicateHandle(CUR, e, CUR, &d, SYNCHRONIZE, 0, 0); s = mi_NtSetEventBoostPriority(d); w = WaitForSingleObject(e, 0); SAY("NtSetEventBoostPriority/no_access", "%08lX set=%lu", CODE(s), w); CloseHandle(d); CloseHandle(e); e = CreateEventW(NULL, 1, 0, NULL); s = mi_NtSetEventBoostPriority(e); w = WaitForSingleObject(e, 0); SAY("NtSetEventBoostPriority/manual", "%08lX set=%lu", CODE(s), w); CloseHandle(e); }
    SAY("NtRegisterThreadTerminatePort/bad", "%08lX", CODE(mi_NtRegisterThreadTerminatePort((HANDLE)0xabc4)));
    RevertToSelf(); if (k) RegCloseKey(k); if (h != INVALID_HANDLE_VALUE) CloseHandle(h); CloseHandle(lua); CloseHandle(t);
}
static void q_misc3(void) { if (sizeof(void *) == 8 && mi_get()) { mi_registry(); mi_languages(); mi_power(); mi_privileged(); } }
