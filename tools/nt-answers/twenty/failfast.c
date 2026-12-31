/* SPDX-License-Identifier: LGPL-2.1-or-later
 * RoFailFastWithErrorContext：程序自己说「没法往下走了」，别人看到的异常号、进程的退出码是什么；带不带错误信息各一回 */
#include <windows.h>
#include <roapi.h>
#include <stdio.h>
static LONG CALLBACK seen( EXCEPTION_POINTERS *e ) { printf( "handler %08lx\n", e->ExceptionRecord->ExceptionCode ); fflush( stdout ); return EXCEPTION_CONTINUE_SEARCH; }
int main( int argc, char **argv )
{
    typedef void (WINAPI *Fail)( HRESULT ); typedef BOOL (WINAPI *Origin)( HRESULT, UINT, const WCHAR * );
    HMODULE m = LoadLibraryA( "combase.dll" ); Fail fail = (Fail)GetProcAddress( m, "RoFailFastWithErrorContext" ); Origin origin = (Origin)GetProcAddress( m, "RoOriginateErrorW" );
    static const char *names[] = { "plain", "said", "zero" }; int i; char path[MAX_PATH], cmd[MAX_PATH + 40];
    if (argc > 2) {
        SetErrorMode( SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX ); AddVectoredExceptionHandler( 1, seen ); RoInitialize( 1 );
        if (!strcmp( argv[2], "said" )) origin( E_ACCESSDENIED, 0, L"not allowed" );
        fail( !strcmp( argv[2], "zero" ) ? S_OK : E_ACCESSDENIED ); printf( "came back\n" ); return 5;
    }
    GetModuleFileNameA( 0, path, MAX_PATH );
    for (i = 0; i < 3; i++)
    {
        STARTUPINFOA si = { sizeof si }; PROCESS_INFORMATION pi; DEBUG_EVENT ev; int go = 1, first = 1;
        printf( "-- %s\n", names[i] ); fflush( stdout ); sprintf( cmd, "\"%s\" child %s", path, names[i] );
        if (!CreateProcessA( 0, cmd, 0, 0, TRUE, DEBUG_ONLY_THIS_PROCESS, 0, 0, &si, &pi )) { printf( "no child %lu\n", GetLastError() ); continue; }
        while (go && WaitForDebugEvent( &ev, 20000 ))
        {
            DWORD how = DBG_CONTINUE;
            if (ev.dwDebugEventCode == EXCEPTION_DEBUG_EVENT) {
                EXCEPTION_RECORD *r = &ev.u.Exception.ExceptionRecord;
                if (first && r->ExceptionCode == EXCEPTION_BREAKPOINT) first = 0;
                else { how = DBG_EXCEPTION_NOT_HANDLED; if (r->ExceptionCode != 0x40080201 && r->ExceptionCode != 0x406d1388) printf( "debugger: %08lx, chance %d, flags %lx, %lu numbers\n", r->ExceptionCode, ev.u.Exception.dwFirstChance ? 1 : 2, r->ExceptionFlags, r->NumberParameters ); }
            }
            else if (ev.dwDebugEventCode == EXIT_PROCESS_DEBUG_EVENT) { printf( "left with %08lx\n", ev.u.ExitProcess.dwExitCode ); go = 0; }
            else if (ev.dwDebugEventCode == LOAD_DLL_DEBUG_EVENT) CloseHandle( ev.u.LoadDll.hFile );
            ContinueDebugEvent( ev.dwProcessId, ev.dwThreadId, how );
        }
        fflush( stdout ); CloseHandle( pi.hProcess ); CloseHandle( pi.hThread );
    }
    return 0;
}
