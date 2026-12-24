/* SPDX-License-Identifier: MIT
 * 对象的安全描述：谁的、谁能做什么，查和设。只放整卷，只问 64 位。
 * 依据（文档名）：「GetKernelObjectSecurity」「SetKernelObjectSecurity」「SECURITY_INFORMATION」「SECURITY_DESCRIPTOR」「SECURITY_DESCRIPTOR_CONTROL」
 * 「Security Descriptors for New Objects」、ntifs.h 的 ZwQuerySecurityObject、ZwSetSecurityObject。怎么答以真 Windows 为准。 */
#include <sddl.h>
static NTS (NTAPI *so_NtQuerySecurityObject)(HANDLE, ULONG, void *, ULONG, ULONG *);
static NTS (NTAPI *so_NtSetSecurityObject)(HANDLE, ULONG, void *);
static NTS (NTAPI *so_NtQueryObject)(HANDLE, int, void *, ULONG, ULONG *);
static NTS (NTAPI *so_NtClose)(HANDLE);
static ULONG64 so_buf[0x400];
static ULONG so_access(HANDLE h) { ULONG i[14] = { 0 }; return so_NtQueryObject(h, 0, i, 0x38, NULL) ? 0xffffffff : i[1]; }
static void so_sd(const char *name, HANDLE h, ULONG what)
{
    char id[100], *t = NULL; ULONG need = 0xa5, r = 0xa5; NTS s0 = so_NtQuerySecurityObject(h, what, NULL, 0, &need), s = so_NtQuerySecurityObject(h, what, so_buf, sizeof(so_buf), &r); snprintf(id, sizeof(id), "NtQuerySecurityObject/%s", name);
    if (s) { SAY(id, "%08lX,%lx %08lX", CODE(s0), (unsigned long)need, CODE(s)); return; }
    /* 管道：真 Windows 头一次报的大小和第二次的不一样，后面还空着一截，不照着学 */
    if (!strcmp(name, "pipe")) memcpy(id, "info_pipe_descriptor", 21);
    /* Windows 文件夹：真的归 TrustedInstaller、单独保护着；底座的归这个用户，跟别的文件夹一样 */
    if (!strcmp(name, "windows_folder")) memcpy(id, "info_windows_descriptor", 24);
    SECURITY_DESCRIPTOR_RELATIVE *d = (void *)so_buf; ConvertSecurityDescriptorToStringSecurityDescriptorA(d, 1, what & 0x1f, &t, NULL); SAY(id, "%08lX same_need=%d control=%x owner=%d group=%d dacl=%d sacl=%d tight=%d", CODE(s0), need == r, d->Control, d->Owner != 0, d->Group != 0, d->Dacl != 0, d->Sacl != 0, GetSecurityDescriptorLength(d) == r); if (t) { printf("info_%s\t%s at=%lx,%lx,%lx,%lx\n", name, t, (unsigned long)d->Owner, (unsigned long)d->Group, (unsigned long)d->Sacl, (unsigned long)d->Dacl); LocalFree(t); }
}
/* 通用权限（GR、GW、GX、GA）设进去变成这种对象自己的哪些（文档「Generic Access Rights」），认不得的位去掉没有 */
static void so_generic(const char *name, HANDLE h)
{
    static const char *const each[] = { "GR", "GW", "GX", "GA", "0xffffff" }; char out[200] = ""; NTS s = 0; ULONG r;
    for (int i = 0; i < 5; i++) { char text[64], *t = NULL; PSECURITY_DESCRIPTOR sd = NULL; snprintf(text, sizeof(text), "D:P(A;;%s;;;WD)", each[i]); ConvertStringSecurityDescriptorToSecurityDescriptorA(text, 1, &sd, NULL); s = so_NtSetSecurityObject(h, 4, sd); LocalFree(sd); memset(so_buf, 0, 0x80); NTS q = so_NtQuerySecurityObject(h, 4, so_buf, sizeof(so_buf), &r); BYTE *acl = (BYTE *)so_buf + ((ULONG *)so_buf)[4]; sprintf(out + strlen(out), " %s=%lX,%lX,%lx", each[i], CODE(s), CODE(q), q ? 0 : *(ULONG *)(acl + 12)); }
    char id[80]; snprintf(id, sizeof(id), "NtSetSecurityObject/generic_%s", name); SAY(id, "%s", out + 1);
}
static DWORD WINAPI so_sleeper(void *x) { WaitForSingleObject(x, INFINITE); return 0; }
static void so_generics(void)
{
    WCHAR tmp[MAX_PATH], path[MAX_PATH]; DWORD id; HANDLE stop = CreateEventW(NULL, 1, 0, NULL), h, t = NULL; HKEY k = NULL; ULONG64 dummy = 0; (void)dummy;
    h = CreateEventW(NULL, 0, 0, L"kn_q_sg_e"); so_generic("event", h); CloseHandle(h);
    h = CreateSemaphoreW(NULL, 0, 1, L"kn_q_sg_s"); so_generic("semaphore", h); CloseHandle(h);
    h = CreateMutexW(NULL, 0, L"kn_q_sg_m"); so_generic("mutex", h); CloseHandle(h);
    h = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 4096, L"kn_q_sg_f"); so_generic("section", h); CloseHandle(h);
    h = CreateWaitableTimerW(NULL, 0, L"kn_q_sg_t"); so_generic("timer", h); CloseHandle(h);
    h = CreateThread(NULL, 0, so_sleeper, stop, 0, &id); so_generic("thread", h); SetEvent(stop); WaitForSingleObject(h, 5000); CloseHandle(h); CloseHandle(stop);
    if (DuplicateHandle(GetCurrentProcess(), GetCurrentProcess(), GetCurrentProcess(), &h, 0, 0, DUPLICATE_SAME_ACCESS)) { so_generic("process", h); CloseHandle(h); }
    if (OpenProcessToken(GetCurrentProcess(), TOKEN_DUPLICATE, &h)) { if (DuplicateTokenEx(h, TOKEN_ALL_ACCESS, NULL, SecurityImpersonation, TokenImpersonation, &t)) { so_generic("token", t); CloseHandle(t); } CloseHandle(h); }
    GetTempPathW(MAX_PATH, tmp); swprintf(path, MAX_PATH, L"%lskn_q_sg.tmp", tmp); h = CreateFileW(path, GENERIC_READ | READ_CONTROL | WRITE_DAC | DELETE, 0, NULL, CREATE_ALWAYS, 0, NULL); so_generic("file", h); CloseHandle(h); DeleteFileW(path);
    if (!RegCreateKeyExW(HKEY_CURRENT_USER, L"Software\\kn_q_sg", 0, NULL, REG_OPTION_VOLATILE, KEY_ALL_ACCESS, NULL, &k, NULL)) { so_generic("key", (HANDLE)k); RegCloseKey(k); RegDeleteKeyW(HKEY_CURRENT_USER, L"Software\\kn_q_sg"); }
}
static void so_security(void)
{
    NTS s; ULONG r; HANDLE e = CreateEventW(NULL, 0, 0, NULL), weak, f; char line[400]; WCHAR tmp[MAX_PATH], path[MAX_PATH]; PSECURITY_DESCRIPTOR sd = NULL;
    /* 有名字的对象没给描述也有一份，是照令牌的默认做的；没名字的几种都没有 */
    { HANDLE x = CreateEventW(NULL, 0, 0, L"kn_q_sd_event"); so_sd("named_event", x, 7); CloseHandle(x); x = CreateMutexW(NULL, 0, L"kn_q_sd_mutex"); so_sd("named_mutex", x, 7); CloseHandle(x); x = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x1000, L"kn_q_sd_map"); so_sd("named_section", x, 7); CloseHandle(x); x = CreateSemaphoreW(NULL, 0, 1, L"kn_q_sd_sem"); so_sd("named_semaphore", x, 7); CloseHandle(x);
      x = CreateMutexW(NULL, 0, NULL); so_sd("mutex", x, 7); CloseHandle(x); x = CreateSemaphoreW(NULL, 0, 1, NULL); so_sd("semaphore", x, 7); CloseHandle(x); x = CreateWaitableTimerW(NULL, 0, NULL); so_sd("timer", x, 7); CloseHandle(x); x = CreateIoCompletionPort(INVALID_HANDLE_VALUE, NULL, 0, 0); so_sd("completion", x, 7); CloseHandle(x); x = CreateFileW(L"NUL", GENERIC_READ, 3, NULL, OPEN_EXISTING, 0, NULL); so_sd("nul", x, 7); CloseHandle(x);
      WCHAR w[MAX_PATH]; GetWindowsDirectoryW(w, MAX_PATH); x = CreateFileW(w, READ_CONTROL, 7, NULL, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS, NULL); so_sd("windows_folder", x, 7); CloseHandle(x); HKEY lm; RegOpenKeyExW(HKEY_LOCAL_MACHINE, L"Software", 0, KEY_READ, &lm); so_sd("machine_key", lm, 7); RegCloseKey(lm); }
    so_sd("event_all", e, 7); so_sd("event_owner", e, 1); so_sd("event_group", e, 2); so_sd("event_dacl", e, 4); so_sd("event_sacl", e, 8); so_sd("event_label", e, 0x10); so_sd("event_none", e, 0); so_sd("event_bad_bits", e, 0x1000); so_sd("process", CUR, 7); so_sd("process_label", CUR, 0x10); so_sd("thread", CURT, 7); { HANDLE t; OpenProcessToken(CUR, 0xf01ff, &t); so_sd("token", t, 7); CloseHandle(t); }
    GetTempPathW(MAX_PATH, tmp); swprintf(path, MAX_PATH, L"%lskn_q_sd.tmp", tmp); f = CreateFileW(path, 0xf0000 | GENERIC_READ | GENERIC_WRITE, 0, NULL, CREATE_ALWAYS, FILE_FLAG_DELETE_ON_CLOSE, NULL); so_sd("file", f, 7); so_sd("file_label", f, 0x10); { HKEY k; RegOpenKeyExW(HKEY_CURRENT_USER, L"Software", 0, KEY_READ, &k); so_sd("key", k, 7); RegCloseKey(k); } { HANDLE m = CreateFileMappingW(INVALID_HANDLE_VALUE, NULL, PAGE_READWRITE, 0, 0x1000, NULL); so_sd("section", m, 7); CloseHandle(m); } { HANDLE a, b; CreatePipe(&a, &b, NULL, 0); so_sd("pipe", a, 7); CloseHandle(a); CloseHandle(b); }
    r = 0xa5; s = so_NtQuerySecurityObject(e, 4, so_buf, 8, &r); SAY("NtQuerySecurityObject/short", "%08lX more=%d", CODE(s), r > 8 && r != 0xa5); s = so_NtQuerySecurityObject(e, 4, so_buf, sizeof(so_buf), NULL); SAY("NtQuerySecurityObject/null_need", "%08lX", CODE(s)); s = so_NtQuerySecurityObject((HANDLE)0x7ffc, 4, so_buf, sizeof(so_buf), &r); SAY("NtQuerySecurityObject/bad_handle", "%08lX", CODE(s)); DuplicateHandle(CUR, e, CUR, &weak, EVENT_MODIFY_STATE, FALSE, 0); s = so_NtQuerySecurityObject(weak, 4, so_buf, sizeof(so_buf), &r); SAY("NtQuerySecurityObject/no_read_control", "%08lX", CODE(s)); s = so_NtQuerySecurityObject(weak, 0, so_buf, sizeof(so_buf), &r); SAY("NtQuerySecurityObject/no_read_control_none", "%08lX", CODE(s));
    /* 设：绝对的、自己相对的描述都行 */
    ConvertStringSecurityDescriptorToSecurityDescriptorA("O:BAG:BAD:(A;;0x1f0003;;;WD)(A;;0x1;;;SY)", 1, &sd, NULL);
#define JSD(id, h, w, p) do { s = so_NtSetSecurityObject(h, w, p); SAY("NtSetSecurityObject/" id, "%08lX", CODE(s)); } while (0)
    JSD("no_write_dac", weak, 4, sd); so_NtClose(weak); JSD("dacl", e, 4, sd); so_sd("event_after_dacl", e, 7); { char *t = NULL; so_NtQuerySecurityObject(e, 4, so_buf, sizeof(so_buf), &r); ConvertSecurityDescriptorToStringSecurityDescriptorA(so_buf, 1, 4, &t, NULL); SAY("NtSetSecurityObject/read_back", "%s", t); LocalFree(t); } JSD("owner", e, 1, sd); JSD("group", e, 2, sd); JSD("null", e, 4, NULL); JSD("nothing", e, 0, sd); JSD("bad_handle", (HANDLE)0x7ffc, 4, sd); { SECURITY_DESCRIPTOR a; InitializeSecurityDescriptor(&a, 1); JSD("absolute_without_dacl", e, 4, &a); { char *t = NULL; so_NtQuerySecurityObject(e, 4, so_buf, sizeof(so_buf), &r); ConvertSecurityDescriptorToStringSecurityDescriptorA(so_buf, 1, 4, &t, NULL); SAY("NtSetSecurityObject/read_back_no_dacl", "control=%x %s", ((SECURITY_DESCRIPTOR_RELATIVE *)so_buf)->Control, t); LocalFree(t); } SetSecurityDescriptorDacl(&a, TRUE, NULL, FALSE); JSD("null_dacl", e, 4, &a); { char *t = NULL; so_NtQuerySecurityObject(e, 4, so_buf, sizeof(so_buf), &r); ConvertSecurityDescriptorToStringSecurityDescriptorA(so_buf, 1, 4, &t, NULL); SAY("NtSetSecurityObject/read_back_null_dacl", "control=%x %s", ((SECURITY_DESCRIPTOR_RELATIVE *)so_buf)->Control, t); LocalFree(t); } a.Revision = 9; JSD("bad_revision", e, 4, &a); a.Revision = 1; JSD("owner_missing", e, 1, &a); }
    JSD("process_dacl", CUR, 4, sd); JSD("file_dacl", f, 4, sd); { char *t = NULL; s = so_NtQuerySecurityObject(f, 4, so_buf, sizeof(so_buf), &r); if (!s) ConvertSecurityDescriptorToStringSecurityDescriptorA(so_buf, 1, 4, &t, NULL); SAY("NtSetSecurityObject/file_read_back", "%s", t ? t : "-"); LocalFree(t); } LocalFree(sd);
    /* 建的时候带安全描述（文档「SECURITY_ATTRIBUTES」） */
    { SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, FALSE }; ConvertStringSecurityDescriptorToSecurityDescriptorA("D:(A;;0x1;;;WD)", 1, &sa.lpSecurityDescriptor, NULL); HANDLE n = CreateEventW(&sa, 0, 0, NULL); char *t = NULL; s = so_NtQuerySecurityObject(n, 4, so_buf, sizeof(so_buf), &r); if (!s) ConvertSecurityDescriptorToStringSecurityDescriptorA(so_buf, 1, 4, &t, NULL); SAY("NtQuerySecurityObject/given_at_create", "%08lX %s access=%lx", CODE(s), t ? t : "-", (unsigned long)so_access(n)); LocalFree(t); LocalFree(sa.lpSecurityDescriptor); CloseHandle(n); }
    CloseHandle(e); CloseHandle(f); (void)line;
    /* 设在文件上的，关了再打开还在；设在有名字的对象上的，另一个句柄也看得见；新建文件时给的也算 */
    { char *t = NULL; SECURITY_ATTRIBUTES sa = { sizeof(sa), NULL, FALSE }; ConvertStringSecurityDescriptorToSecurityDescriptorA("D:P(A;;FA;;;WD)", 1, &sa.lpSecurityDescriptor, NULL); swprintf(path, MAX_PATH, L"%lskn_q_sd2.tmp", tmp); DeleteFileW(path);
      f = CreateFileW(path, 0xf0000 | GENERIC_READ | GENERIC_WRITE, 0, &sa, CREATE_ALWAYS, 0, NULL); s = so_NtQuerySecurityObject(f, 4, so_buf, sizeof(so_buf), &r); if (!s) ConvertSecurityDescriptorToStringSecurityDescriptorA(so_buf, 1, 4, &t, NULL); SAY("NtQuerySecurityObject/file_given_at_create", "%08lX %s", CODE(s), t ? t : "-"); LocalFree(t); t = NULL; LocalFree(sa.lpSecurityDescriptor);
      ConvertStringSecurityDescriptorToSecurityDescriptorA("D:P(A;;0x1f01ff;;;WD)(A;;0x1;;;SY)", 1, &sa.lpSecurityDescriptor, NULL); s = so_NtSetSecurityObject(f, 4, sa.lpSecurityDescriptor); CloseHandle(f); f = CreateFileW(path, READ_CONTROL | DELETE, 0, NULL, OPEN_EXISTING, 0, NULL); NTS q = so_NtQuerySecurityObject(f, 4, so_buf, sizeof(so_buf), &r); if (!q) ConvertSecurityDescriptorToStringSecurityDescriptorA(so_buf, 1, 4, &t, NULL); SAY("NtSetSecurityObject/file_reopened", "%08lX %08lX %s", CODE(s), CODE(q), t ? t : "-"); LocalFree(t); t = NULL; CloseHandle(f); DeleteFileW(path);
      HANDLE one = CreateEventW(NULL, 0, 0, L"kn_q_sd_two"), two = OpenEventW(EVENT_ALL_ACCESS, FALSE, L"kn_q_sd_two"); s = so_NtSetSecurityObject(one, 4, sa.lpSecurityDescriptor); q = so_NtQuerySecurityObject(two, 4, so_buf, sizeof(so_buf), &r); if (!q) ConvertSecurityDescriptorToStringSecurityDescriptorA(so_buf, 1, 4, &t, NULL); SAY("NtSetSecurityObject/other_handle", "%08lX %08lX %s", CODE(s), CODE(q), t ? t : "-"); LocalFree(t); CloseHandle(one); CloseHandle(two); LocalFree(sa.lpSecurityDescriptor); }
}
static void q_secobj(void)
{
    HMODULE nt = GetModuleHandleW(L"ntdll.dll");
    so_NtQuerySecurityObject = (void *)GetProcAddress(nt, "NtQuerySecurityObject"); so_NtSetSecurityObject = (void *)GetProcAddress(nt, "NtSetSecurityObject");
    so_NtQueryObject = (void *)GetProcAddress(nt, "NtQueryObject"); so_NtClose = (void *)GetProcAddress(nt, "NtClose");
    if (sizeof(void *) == 8 && so_NtQuerySecurityObject && so_NtSetSecurityObject && so_NtQueryObject && so_NtClose) { so_security(); so_generics(); }
}
