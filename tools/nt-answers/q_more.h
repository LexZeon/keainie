/* SPDX-License-Identifier: MIT
 * 后来补的系统调用的题：一组一个 q_*.h，每组开一个子进程跑（probe.exe part <组>）。有的题改了自己进程的样子就回不去
 * （优先级、减灾、令牌），分开跑谁也不影响谁；一组崩了，别的组照样有答案。
 * 只问一组：probe.exe only <组>。 */
#include "q_calls.h"
#include "q_infoset.h"
#include "q_infoset2.h"
#include "q_vmx.h"
#include "q_vmx2.h"
#include "q_token2.h"
#include "q_secobj.h"
#include "q_misc3.h"
#include "q_dirs.h"
#include "q_misc4.h"

static const struct { const WCHAR *name; void (*run)(void); } more_parts[] = {
    { L"Calls", q_calls },
    { L"Infoset", q_infoset },
    { L"Infoset2", q_infoset2 },
    { L"Vmx", q_vmx },
    { L"Vmx2", q_vmx2 },
    { L"Token2", q_token2 },
    { L"Secobj", q_secobj },
    { L"Misc3", q_misc3 },
    { L"Dirs", q_dirs },
    { L"Misc4", q_misc4 },
};
static int more_part(const WCHAR *name)
{
    for (unsigned i = 0; i < sizeof(more_parts) / sizeof(more_parts[0]); i++)
        if (!wcscmp(name, more_parts[i].name)) { more_parts[i].run(); return 1; }
    return 0;
}
static void q_more(void)
{
    WCHAR self[MAX_PATH], line[MAX_PATH + 40];
    GetModuleFileNameW(NULL, self, MAX_PATH);
    for (unsigned i = 0; i < sizeof(more_parts) / sizeof(more_parts[0]); i++) {
        STARTUPINFOW si; PROCESS_INFORMATION pi; DWORD code = 0;
        memset(&si, 0, sizeof(si)); si.cb = sizeof(si); fflush(stdout);
        swprintf(line, MAX_PATH + 40, L"\"%ls\" part %ls", self, more_parts[i].name);
        if (!CreateProcessW(self, line, NULL, NULL, TRUE, 0, NULL, NULL, &si, &pi)) { fprintf(stderr, "开不了 %ls：%lu\n", more_parts[i].name, GetLastError()); continue; }
        if (WaitForSingleObject(pi.hProcess, 60000)) TerminateProcess(pi.hProcess, 99);
        GetExitCodeProcess(pi.hProcess, &code); if (code) fprintf(stderr, "%ls 这一组退出码 %lx\n", more_parts[i].name, code);
        CloseHandle(pi.hProcess); CloseHandle(pi.hThread);
    }
}
