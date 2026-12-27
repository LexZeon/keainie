/* SPDX-License-Identifier: MIT
 * 依据微软「Creating a Pseudoconsole session」、随程序分发的 conpty.dll 导出表和
 * node-pty 的公开接口 src/win/conpty.h。两套名字里的创建、改大小和关闭都用同一个
 * kernel32 的 HPCON（见 conpty.def），交给 UpdateProcThreadAttribute 时不用拆开。
 * 其余扩展不能拿普通创建顶替（特别是指定用户），底座还没有的明确答 E_NOTIMPL。 */
#define _WIN32_WINNT 0x0a00
#include <windows.h>
#include <stdbool.h>
#define API __declspec(dllexport)

API HRESULT WINAPI ConptyCreatePseudoConsoleAsUser(HANDLE token, COORD size, HANDLE in, HANDLE out,
                                                  DWORD flags, HPCON *pc)
{
    (void)token; (void)size; (void)in; (void)out; (void)flags; (void)pc;
    return E_NOTIMPL;
}
API HRESULT WINAPI ConptyPackPseudoConsole(HANDLE process, HANDLE ref, HANDLE signal, HPCON *pc)
{
    (void)process; (void)ref; (void)signal; (void)pc;
    return E_NOTIMPL;
}
API HRESULT WINAPI ConptyClearPseudoConsole(HPCON pc) { (void)pc; return E_NOTIMPL; }
API HRESULT WINAPI ClearPseudoConsole(HPCON pc) { return ConptyClearPseudoConsole(pc); }
API HRESULT WINAPI ConptyReparentPseudoConsole(HPCON pc, HWND parent)
{
    (void)pc; (void)parent;
    return E_NOTIMPL;
}
API HRESULT WINAPI ConptyShowHidePseudoConsole(HPCON pc, bool show)
{
    (void)pc; (void)show;
    return E_NOTIMPL;
}
/* 文档「ReleasePseudoConsole」：交出会话的所有权后还要能改大小、关闭。
 * 旧运行时没有这个入口，不能在这里提前关闭。 */
API HRESULT WINAPI ConptyReleasePseudoConsole(HPCON pc)
{
    typedef HRESULT (WINAPI *Release)(HPCON);
    union { FARPROC proc; Release release; } fn;
    fn.proc = GetProcAddress(GetModuleHandleW(L"kernel32.dll"), "ReleasePseudoConsole");
    return fn.proc ? fn.release(pc) : E_NOTIMPL;
}
/* 文档「ClosePseudoConsole」：关闭并让客户退出。系统入口没有单独指定等待时限的参数。 */
API void WINAPI ConptyClosePseudoConsoleTimeout(HPCON pc, DWORD timeout)
{
    (void)timeout;
    ClosePseudoConsole(pc);
}
