/* SPDX-License-Identifier: MIT
 * 起始环境（第四十四批）：程序一开始拿到哪些环境变量。三组，题名都在 CreateProcess/env_ 下：
 * - env_default_*：CreateEnvironmentBlock（userenv.dll，不继承当前进程的）给的「这个用户的新进程默认有的环境」，和谁启动探针无关；
 * - env_self_*：探针自己的环境里，32 位进程会被改写的那几个（PROCESSOR_ARCHITECTURE、ProgramFiles 这些）；
 * - env_child_*：CreateProcessW 给 NULL、给一份自己的环境块时，子进程看到的是什么（多没多、少没少、次序、隐藏的 =C:）。
 * 只打和用户无关的：系统的固定路径原样打；用户名、电脑名、用户文件夹、处理器型号只打有没有、对不对得上，不打原文。
 * 依据：文档「CreateEnvironmentBlock function (userenv.h)」「CreateProcessW function」（环境块的格式、CREATE_UNICODE_ENVIRONMENT、
 * 自己给环境块时 =C: 这种当前目录要自己放进去）、「Changing Environment Variables」「GetEnvironmentStringsW」「GetEnvironmentVariableW」
 * 「WOW64 Implementation Details」（32 位进程的 PROCESSOR_ARCHITECTURE、PROCESSOR_ARCHITEW6432、ProgramFiles）。
 * 题的设计参照 Codex T-237 的题稿，代码自己写。只放在 probe.c 里，用到 q_spawn.h 的 spawn_end。 */

/* 查有没有的那些名字，答案里一个名字一个字：1 有、0 没有 */
static const WCHAR *const env_names[] = {
    L"SystemRoot", L"windir", L"ComSpec", L"PATH", L"PATHEXT", L"TEMP", L"TMP", L"USERPROFILE", L"ALLUSERSPROFILE", L"ProgramData",
    L"PUBLIC", L"ProgramFiles", L"ProgramFiles(x86)", L"ProgramW6432", L"CommonProgramFiles", L"CommonProgramFiles(x86)",
    L"CommonProgramW6432", L"SystemDrive", L"OS", L"PROCESSOR_ARCHITECTURE", L"PROCESSOR_ARCHITEW6432", L"NUMBER_OF_PROCESSORS",
    L"PROCESSOR_IDENTIFIER", L"PROCESSOR_LEVEL", L"PROCESSOR_REVISION", L"COMPUTERNAME", L"USERNAME", L"USERDOMAIN", L"APPDATA",
    L"LOCALAPPDATA", L"HOMEDRIVE", L"HOMEPATH", L"DriverData", L"PSModulePath",
};
#define ENV_NAMES (int)(sizeof(env_names) / sizeof(env_names[0]))

/* 在一块环境里找 name（名字不分大小写，=C: 这种隐藏的不算）。找到了把值放进 out 返回 1 */
static int env_find(const WCHAR *block, const WCHAR *name, WCHAR *out, size_t n)
{
    size_t len = wcslen(name);
    for (; *block; block += wcslen(block) + 1) {
        if (block[0] != '=' && !_wcsnicmp(block, name, len) && block[len] == '=') {
            if (out) { wcsncpy(out, block + len + 1, n - 1); out[n - 1] = 0; }
            return 1;
        }
    }
    if (out) out[0] = 0;
    return 0;
}

/* 一块环境里有几项、隐藏的几项、名字是不是不分大小写从小到大排好的 */
static void env_shape(const WCHAR *block, int *count, int *hidden, int *sorted)
{
    const WCHAR *last = NULL;
    *count = *hidden = 0; *sorted = 1;
    for (; *block; block += wcslen(block) + 1) {
        (*count)++;
        if (block[0] == '=') (*hidden)++;
        else {
            if (last && _wcsicmp(last, block) > 0) *sorted = 0;
            last = block;
        }
    }
}

/* 整块（到两个 0 为止）的 FNV-1a，两个进程比是不是同一块 */
static ULONG env_hash(const WCHAR *block)
{
    ULONG h = 2166136261u; const WCHAR *p = block;
    for (;;) {
        h = (h ^ *p) * 16777619u;
        if (!p[0] && (p == block || !p[-1])) break;
        p++;
    }
    return h;
}

/* 打值：没有的打 - */
static void env_say_value(const char *id, const WCHAR *block, const WCHAR *name)
{
    WCHAR v[512];
    if (env_find(block, name, v, 512)) SAY(id, "%ls", v); else SAY(id, "-");
}

/* PATH 里有哪几个系统文件夹、次序：a 是 系统目录\system32、b 系统目录、c system32\Wbem、d system32\WindowsPowerShell\v1.0、e system32\OpenSSH。
 * 不分大小写，末尾的 \ 不算，写成 %SystemRoot% 没展开的也认 */
static void env_path(const char *id, const WCHAR *block)
{
    static const WCHAR *const tails[] = { L"\\system32", L"", L"\\system32\\Wbem", L"\\system32\\WindowsPowerShell\\v1.0", L"\\system32\\OpenSSH" };
    WCHAR path[8192], root[MAX_PATH], one[MAX_PATH * 2], want[MAX_PATH * 2], *part, *next; char order[8]; int n = 0, i, seen[5] = { 0 };
    size_t len;
    if (!env_find(block, L"PATH", path, 8192) || !env_find(block, L"SystemRoot", root, MAX_PATH)) { SAY(id, "-"); return; }
    for (part = path; part; part = next) {
        next = wcschr(part, ';');
        if (next) *next++ = 0;
        wcsncpy(one, part, MAX_PATH * 2 - 1); one[MAX_PATH * 2 - 1] = 0;
        len = wcslen(one);
        while (len && one[len - 1] == '\\') one[--len] = 0;
        for (i = 0; i < 5; i++) {
            swprintf(want, MAX_PATH * 2, L"%ls%ls", root, tails[i]);
            if (!seen[i] && (!_wcsicmp(one, want) || (swprintf(want, MAX_PATH * 2, L"%%SystemRoot%%%ls", tails[i]), !_wcsicmp(one, want)))) {
                seen[i] = 1; order[n++] = (char)('a' + i);
            }
        }
    }
    order[n] = 0;
    SAY(id, "%s", n ? order : "none");
}

/* 用户那几个只答对不对得上：用户文件夹在 系统盘\Users\ 下、是个文件夹；APPDATA、LOCALAPPDATA 在它下面的 AppData\Roaming、AppData\Local；
 * HOMEDRIVE 加 HOMEPATH 就是它；TEMP 是 LOCALAPPDATA\Temp；TMP 和 TEMP 一样 */
static void env_user(const char *id, const WCHAR *block)
{
    WCHAR profile[MAX_PATH], drive[16], v[MAX_PATH], w[MAX_PATH * 2], local[MAX_PATH], temp[MAX_PATH]; DWORD a;
    int under = 0, roaming = 0, loc = 0, home = 0, t = 0, tmp = 0;
    if (!env_find(block, L"USERPROFILE", profile, MAX_PATH)) { SAY(id, "-"); return; }
    if (env_find(block, L"SystemDrive", drive, 16)) {
        swprintf(w, MAX_PATH * 2, L"%ls\\Users\\", drive);
        a = GetFileAttributesW(profile);
        under = !_wcsnicmp(profile, w, wcslen(w)) && a != INVALID_FILE_ATTRIBUTES && (a & FILE_ATTRIBUTE_DIRECTORY);
    }
    swprintf(w, MAX_PATH * 2, L"%ls\\AppData\\Roaming", profile);
    roaming = env_find(block, L"APPDATA", v, MAX_PATH) && !_wcsicmp(v, w);
    swprintf(w, MAX_PATH * 2, L"%ls\\AppData\\Local", profile);
    loc = env_find(block, L"LOCALAPPDATA", local, MAX_PATH) && !_wcsicmp(local, w);
    if (env_find(block, L"HOMEDRIVE", drive, 16) && env_find(block, L"HOMEPATH", v, MAX_PATH)) {
        swprintf(w, MAX_PATH * 2, L"%ls%ls", drive, v);
        home = !_wcsicmp(w, profile);
    }
    if (env_find(block, L"TEMP", temp, MAX_PATH)) {
        swprintf(w, MAX_PATH * 2, L"%ls\\Temp", local);
        t = !_wcsicmp(temp, w);
        tmp = env_find(block, L"TMP", v, MAX_PATH) && !_wcsicmp(v, temp);
    }
    SAY(id, "profile=%d appdata=%d local=%d home=%d temp=%d tmp=%d", under, roaming, loc, home, t, tmp);
}

/* 名字出现的次序（第四十四批补题）：env_names 里的第几个，按块里的先后排，每个用一个字（0-9、a-z 依次） */
static void env_order(const char *id, const WCHAR *block)
{
    static const char digits[] = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
    char got[ENV_NAMES + 1]; int n = 0, i; size_t len;
    for (; *block && n < ENV_NAMES; block += wcslen(block) + 1) {
        for (i = 0; i < ENV_NAMES; i++) {
            len = wcslen(env_names[i]);
            if (block[0] != '=' && !_wcsnicmp(block, env_names[i], len) && block[len] == '=') { got[n++] = digits[i]; break; }
        }
    }
    got[n] = 0;
    SAY(id, "%s", got);
}

/* 和别处对得上吗（只打 1/0，不打值）：处理器个数、PROCESSOR_LEVEL、PROCESSOR_REVISION 和 GetSystemInfo 的；
 * PROCESSOR_IDENTIFIER 照「<厂商的叫法> Family <级别> Model <型号> Stepping <步进>, <厂商>」的样子能不能由那两个拼出来；
 * 用户名、电脑名和 GetUserNameW、GetComputerNameW 的，USERDOMAIN 是不是电脑名，USERPROFILE 是不是 \Users\<用户名> */
static void env_agree(const char *id, const WCHAR *block)
{
    SYSTEM_INFO si; WCHAR v[256], w[256], name[256], profile[MAX_PATH]; DWORD n = 256; unsigned family, model, stepping;
    int cpus = 0, level = 0, revision = 0, identifier = 0, user = 0, computer = 0, domain = 0, folder = 0;
    GetNativeSystemInfo(&si);
    if (env_find(block, L"NUMBER_OF_PROCESSORS", v, 256)) cpus = wcstoul(v, NULL, 10) == si.dwNumberOfProcessors;
    if (env_find(block, L"PROCESSOR_LEVEL", v, 256)) level = wcstoul(v, NULL, 10) == si.wProcessorLevel;
    swprintf(w, 256, L"%04x", si.wProcessorRevision);
    if (env_find(block, L"PROCESSOR_REVISION", v, 256)) revision = !_wcsicmp(v, w);
    if (env_find(block, L"PROCESSOR_IDENTIFIER", v, 256) && swscanf(wcschr(v, L' ') ? wcschr(v, L' ') : v, L" Family %u Model %u Stepping %u,", &family, &model, &stepping) == 3)
        identifier = family == si.wProcessorLevel && model == (unsigned)(si.wProcessorRevision >> 8) && stepping == (unsigned)(si.wProcessorRevision & 0xff);
    if (env_find(block, L"USERNAME", v, 256) && GetUserNameW(name, &n)) user = !_wcsicmp(v, name);
    n = 256;
    if (env_find(block, L"COMPUTERNAME", v, 256) && GetComputerNameW(w, &n)) {
        computer = !_wcsicmp(v, w);
        domain = env_find(block, L"USERDOMAIN", v, 256) && !_wcsicmp(v, w);
    }
    if (env_find(block, L"USERPROFILE", profile, MAX_PATH) && env_find(block, L"USERNAME", v, 256)) {
        swprintf(w, 256, L"\\Users\\%ls", v);
        folder = wcslen(profile) >= wcslen(w) && !_wcsicmp(profile + wcslen(profile) - wcslen(w), w);
    }
    SAY(id, "cpus=%d level=%d revision=%d identifier=%d user=%d computer=%d domain=%d folder=%d", cpus, level, revision, identifier, user, computer, domain, folder);
}

/* PSModulePath 里有没有两处系统的（%ProgramFiles%\WindowsPowerShell\Modules、系统目录\system32\WindowsPowerShell\v1.0\Modules），先后，一共几段 */
static void env_psmodules(const char *id, const WCHAR *block)
{
    WCHAR path[4096], root[MAX_PATH], files[MAX_PATH], want[MAX_PATH * 2], *part, *next; int n = 0, pf = 0, sys = 0;
    if (!env_find(block, L"PSModulePath", path, 4096) || !env_find(block, L"SystemRoot", root, MAX_PATH) || !env_find(block, L"ProgramFiles", files, MAX_PATH)) { SAY(id, "-"); return; }
    for (part = path; part; part = next) {
        next = wcschr(part, ';');
        if (next) *next++ = 0;
        if (!*part) continue;
        n++;
        swprintf(want, MAX_PATH * 2, L"%ls\\WindowsPowerShell\\Modules", files);
        if (!_wcsicmp(part, want)) pf = n;
        swprintf(want, MAX_PATH * 2, L"%ls\\system32\\WindowsPowerShell\\v1.0\\Modules", root);
        if (!_wcsicmp(part, want)) sys = n;
    }
    SAY(id, "programfiles=%d system=%d parts=%d", pf, sys, n);
}

static void env_names_of(const char *id, const WCHAR *block)
{
    char got[ENV_NAMES + 1]; int i;
    for (i = 0; i < ENV_NAMES; i++) got[i] = env_find(block, env_names[i], NULL, 0) ? '1' : '0';
    got[ENV_NAMES] = 0;
    SAY(id, "%s", got);
}

/* 子进程这边（命令行第二段是 env）：照第三段做，结果放进退出码 44xx */
static const WCHAR env_given[] = L"=C:=C:\\k44\0A44=one\0b44=Two\0K44=\x4e2d\x6587\0";
static const WCHAR env_unsorted[] = L"Z44=z\0A44=a\0m44=m\0";
static int env_child(int argc, WCHAR **argv)
{
    WCHAR *block = GetEnvironmentStringsW(), v[64]; int count, hidden, sorted, bits = 0;
    if (!block) return 0x44EE;
    env_shape(block, &count, &hidden, &sorted);
    if (!wcscmp(argv[2], L"same") && argc == 4) bits = env_hash(block) == wcstoul(argv[3], NULL, 16);
    else if (!wcscmp(argv[2], L"given")) {
        /* 1：整块和给的一字不差（没多没少、次序一样）；2：看得见 SystemRoot；4：块里有 =C:；8：K44 的中文值对；项数放在 8..15 */
        bits = (!memcmp(block, env_given, sizeof(env_given)) ? 1 : 0) | (env_find(block, L"SystemRoot", NULL, 0) ? 2 : 0);
        bits |= (hidden ? 4 : 0) | (GetEnvironmentVariableW(L"K44", v, 64) && !wcscmp(v, L"\x4e2d\x6587") ? 8 : 0) | (count & 0xff) << 8;
    }
    else if (!wcscmp(argv[2], L"unsorted")) bits = (!memcmp(block, env_unsorted, sizeof(env_unsorted)) ? 1 : 0) | (sorted ? 2 : 0) | (count & 0xff) << 8;
    else if (!wcscmp(argv[2], L"empty")) bits = (env_find(block, L"SystemRoot", NULL, 0) ? 2 : 0) | (count & 0xff) << 8;
    else if (!wcscmp(argv[2], L"ansi")) bits = (!memcmp(block, L"A44=x\0", sizeof(L"A44=x\0")) ? 1 : 0) | (count & 0xff) << 8;
    else { FreeEnvironmentStringsW(block); return 2; }
    FreeEnvironmentStringsW(block);
    return 0x440000 | bits;
}

/* 父进程这边：开探针自己，命令行是「"探针路径" env <rest>」，环境块照 env、flags 给 */
static void env_ask(const char *id, const WCHAR *rest, DWORD flags, const void *env)
{
    WCHAR exe[MAX_PATH], line[MAX_PATH * 3]; STARTUPINFOW si; PROCESS_INFORMATION pi;
    memset(&si, 0, sizeof(si)); si.cb = sizeof(si);
    GetModuleFileNameW(NULL, exe, MAX_PATH);
    swprintf(line, MAX_PATH * 3, L"\"%ls\" env %ls", exe, rest);
    if (CreateProcessW(NULL, line, NULL, NULL, FALSE, flags, (void *)env, NULL, &si, &pi)) SAY(id, "exit=%lx", (unsigned long)spawn_end(&pi));
    else SAY(id, "created=0 error=%lu", (unsigned long)GetLastError());
}

static void q_env(void)
{
    BOOL (WINAPI *make)(void **, HANDLE, BOOL) = NULL; BOOL (WINAPI *destroy)(void *) = NULL;
    HMODULE userenv = LoadLibraryW(L"userenv.dll"); HANDLE token = NULL; void *made = NULL;
    WCHAR *own, rest[64]; int count, hidden, sorted;

    /* 默认的环境：不继承当前进程的 */
    if (userenv) {
        make = (void *)GetProcAddress(userenv, "CreateEnvironmentBlock");
        destroy = (void *)GetProcAddress(userenv, "DestroyEnvironmentBlock");
    }
    if (make && destroy && OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY | TOKEN_DUPLICATE, &token) && make(&made, token, FALSE)) {
        const WCHAR *b = made;
        env_names_of("CreateProcess/env_default_names", b);
        env_say_value("CreateProcess/env_default_systemroot", b, L"SystemRoot");
        env_say_value("CreateProcess/env_default_windir", b, L"windir");
        env_say_value("CreateProcess/env_default_comspec", b, L"ComSpec");
        env_say_value("CreateProcess/env_default_os", b, L"OS");
        env_say_value("CreateProcess/env_default_systemdrive", b, L"SystemDrive");
        env_say_value("CreateProcess/env_default_programfiles", b, L"ProgramFiles");
        env_say_value("CreateProcess/env_default_programfiles_x86", b, L"ProgramFiles(x86)");
        env_say_value("CreateProcess/env_default_programw6432", b, L"ProgramW6432");
        env_say_value("CreateProcess/env_default_commonprogramfiles", b, L"CommonProgramFiles");
        env_say_value("CreateProcess/env_default_programdata", b, L"ProgramData");
        env_say_value("CreateProcess/env_default_allusersprofile", b, L"ALLUSERSPROFILE");
        env_say_value("CreateProcess/env_default_public", b, L"PUBLIC");
        env_say_value("CreateProcess/env_default_processor_architecture", b, L"PROCESSOR_ARCHITECTURE");
        env_say_value("CreateProcess/env_default_processor_architew6432", b, L"PROCESSOR_ARCHITEW6432");
        env_say_value("CreateProcess/env_default_driverdata", b, L"DriverData");
        env_path("CreateProcess/env_default_path", b);
        env_user("CreateProcess/env_default_user", b);
        env_say_value("CreateProcess/env_default_pathext", b, L"PATHEXT");
        env_say_value("CreateProcess/env_default_homedrive", b, L"HOMEDRIVE");
        env_say_value("CreateProcess/env_default_commonprogramfiles_x86", b, L"CommonProgramFiles(x86)");
        env_say_value("CreateProcess/env_default_commonprogramw6432", b, L"CommonProgramW6432");
        env_order("CreateProcess/env_default_order", b);
        env_agree("CreateProcess/env_default_agree", b);
        env_psmodules("CreateProcess/env_default_psmodulepath", b);
        env_shape(b, &count, &hidden, &sorted);
        SAY("CreateProcess/env_default_shape", "hidden=%d sorted=%d", hidden, sorted);
        destroy(made);
    } else SAY("CreateProcess/env_default_names", "made=0 error=%lu", (unsigned long)GetLastError());
    if (token) CloseHandle(token);

    /* 自己的：32 位进程会被改写的几个 */
    own = GetEnvironmentStringsW();
    if (own) {
        env_say_value("CreateProcess/env_self_processor_architecture", own, L"PROCESSOR_ARCHITECTURE");
        env_say_value("CreateProcess/env_self_processor_architew6432", own, L"PROCESSOR_ARCHITEW6432");
        env_say_value("CreateProcess/env_self_programfiles", own, L"ProgramFiles");
        env_say_value("CreateProcess/env_self_commonprogramfiles", own, L"CommonProgramFiles");
        env_say_value("CreateProcess/env_self_systemroot", own, L"SystemRoot");

        /* 子进程：不给环境块就是父进程的那一块，一字不差 */
        swprintf(rest, 64, L"same %08lx", (unsigned long)env_hash(own));
        FreeEnvironmentStringsW(own);
        env_ask("CreateProcess/env_child_null_same", rest, 0, NULL);
    }
    /* 给了一块：原样到，系统不添不删不排（=C: 也照样到）；没排好的照原样；空的；不带 CREATE_UNICODE_ENVIRONMENT 的 */
    env_ask("CreateProcess/env_child_given", L"given", CREATE_UNICODE_ENVIRONMENT, env_given);
    env_ask("CreateProcess/env_child_unsorted", L"unsorted", CREATE_UNICODE_ENVIRONMENT, env_unsorted);
    env_ask("CreateProcess/env_child_empty", L"empty", CREATE_UNICODE_ENVIRONMENT, L"\0");
    env_ask("CreateProcess/env_child_ansi", L"ansi", 0, "A44=x\0");
    if (userenv) FreeLibrary(userenv);
}
