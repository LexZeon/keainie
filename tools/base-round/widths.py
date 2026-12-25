# SPDX-License-Identifier: LGPL-2.1-or-later
# 每个系统调用的各个参数占几个字节，生成 base/crates/host/src/widths.tsv（底座的 `dirty` 特性和 tools/base-round/dirty.py 用）：
# 一行一个调用，名字、一串数字（第几个数字就是第几个参数：8 指针、句柄、SIZE_T、WPARAM，4 ULONG、BOOL、枚举，2 USHORT，1 BOOLEAN）。
# x64 上比 8 个字节短的参数，高位没定（文档「x64 calling convention」的 Parameter passing）。
#
# 依据：借来的 Wine 的头文件（LGPL-2.1-or-later）里的函数声明 include/winternl.h、ntuser.h、ntgdi.h、ddk/wdm.h，只取「哪个参数是哪种类型」；
# 类型多宽照公开文档「Windows Data Types」。参数一共几个和 Wine 生成的 dlls/ntdll/ntsyscalls.h、dlls/win32u/win32syscalls.h 里的字节数对过，对不上就报错。
#   python3 -I tools/base-round/widths.py <Wine 源码夹> > base/crates/host/src/widths.tsv
import re
import sys
from pathlib import Path

# 文档「Windows Data Types」：指针、句柄、*_PTR、*_T 跟着指针宽；LONG、ULONG、DWORD、BOOL 在 64 位上也是 4 个字节
WIDTHS = {
    8: "ULONG_PTR LONG_PTR DWORD_PTR UINT_PTR INT_PTR SIZE_T SSIZE_T WPARAM LPARAM LRESULT HANDLE LARGE_INTEGER ULARGE_INTEGER ULONGLONG "
    "ULONG64 UINT64 LONGLONG INT64 KAFFINITY HWND HDC HMENU HMODULE HINSTANCE HKL HDESK HWINSTA HICON HCURSOR HBITMAP HBRUSH HPEN HFONT "
    "HRGN HPALETTE HGDIOBJ HIMC HHOOK HWINEVENTHOOK HACCEL HDWP HMONITOR HRAWINPUT HENHMETAFILE HMETAFILE HCOLORSPACE HDROP HDEVNOTIFY "
    "HPOWERNOTIFY PVOID LPVOID LPCVOID PSTR LPSTR LPCSTR PCSTR PWSTR LPWSTR LPCWSTR PCWSTR WNDPROC WNDENUMPROC TIMERPROC WINEVENTPROC "
    "HOOKPROC DLGPROC MONITORENUMPROC GRAYSTRINGPROC DRAWSTATEPROC FARPROC LPRECT LPPOINT PSID PSECURITY_DESCRIPTOR POBJECT_ATTRIBUTES "
    "PLARGE_INTEGER PULARGE_INTEGER PULONG PLONG PUSHORT PBOOLEAN PHANDLE PDWORD LPDWORD PSIZE_T PULONG_PTR PUNICODE_STRING "
    "PCUNICODE_STRING PIO_STATUS_BLOCK PIO_APC_ROUTINE PCONTEXT PCLIENT_ID PLUID PACCESS_MASK PTOKEN_PRIVILEGES PTOKEN_GROUPS "
    "PSECURITY_QUALITY_OF_SERVICE PGENERIC_MAPPING PPRIVILEGE_SET PLPC_MESSAGE PLPC_SECTION_WRITE PLPC_SECTION_READ PNTAPCFUNC PUSER_THREAD_START_ROUTINE "
    "PRTL_THREAD_START_ROUTINE PTIMER_APC_ROUTINE PEXCEPTION_RECORD PFILE_BASIC_INFORMATION PFILE_NETWORK_OPEN_INFORMATION PCHAR PUCHAR PVOID64 "
    "PRTL_ATOM PINITIAL_TEB PFILE_SEGMENT_ELEMENT PNLSTABLEINFO PPS_CREATE_INFO PPS_ATTRIBUTE_LIST PRTL_USER_PROCESS_PARAMETERS "
    "PULONGLONG PTOKEN_USER PTOKEN_OWNER PTOKEN_PRIMARY_GROUP PTOKEN_DEFAULT_DACL PTOKEN_SOURCE LPGUID PDIRECTORY_BASIC_INFORMATION "
    "PKEY_MULTIPLE_VALUE_INFORMATION PWCHAR PHARDERROR_RESPONSE PMEMORY_RANGE_ENTRY LDT_ENTRY".split(),
    4: "ULONG LONG DWORD UINT INT int unsigned BOOL COLORREF ACCESS_MASK NTSTATUS LCID ATOM32 HRESULT SECURITY_INFORMATION FLOAT TOKEN_TYPE "
    "EVENT_TYPE TIMER_TYPE WAIT_TYPE POINTER_INPUT_TYPE ULONG32 UINT32 EXECUTION_STATE FLONG".split(),
    2: "USHORT WORD ATOM RTL_ATOM WCHAR LANGID SHORT SECURITY_DESCRIPTOR_CONTROL".split(),
    1: "BOOLEAN BYTE UCHAR CHAR KIRQL KPROCESSOR_MODE".split(),
}
WIDTH = {name: width for width, names in WIDTHS.items() for name in names}


def main():
    source = Path(sys.argv[1])
    headers = ["winternl.h", "ntuser.h", "ntgdi.h", "winnt.h", "ddk/wdm.h", "winuser.h", "wingdi.h"]
    texts = {}
    for name in headers:
        text = (source / "include" / name).read_text(errors="replace")
        text = re.sub(r"/\*.*?\*/", " ", text, flags=re.S)
        texts[name] = re.sub(r"//[^\n]*", " ", text)
    # 枚举一律 4 个字节
    for text in texts.values():
        for names in re.findall(r"typedef\s+enum\b[^{;]*\{[^}]*\}\s*([^;]*);", text):
            WIDTH.update({n.strip(): 4 for n in names.split(",") if "*" not in n})
    problems, table = [], {}
    for name in ["winternl.h", "ntuser.h", "ntgdi.h"]:
        for function, arguments in re.findall(r"\bWINAPI(?:V)?\s+(Nt\w+|__wine_\w+)\s*\(([^;{]*?)\)\s*(?:DECLSPEC_\w+\s*)?;", texts[name]):
            widths = ""
            arguments = " ".join(arguments.split())
            for one in [] if arguments in ("", "void", "VOID") else arguments.split(","):
                if "*" in one or "[" in one:
                    widths += "8"
                    continue
                if re.search(r"\benum\b", one):
                    widths += "4"
                    continue
                words = [w for w in one.split() if w not in ("const", "CONST", "IN", "OUT", "OPTIONAL")]
                width = WIDTH.get(words[0]) if words else None
                if width is None:
                    problems.append(f"{function}：不认识的类型 {one.strip()}")
                    width = 8
                widths += str(width)
            if table.setdefault(function, widths) != widths:
                problems.append(f"{function}：两处声明不一样 {table[function]} {widths}")
    # 头文件和公开文档不一样的，照文档：锁文件的 Key 是一个数，不是指着它的（文档「NtLockFile」「NtUnlockFile」；
    # highhalf.c 的 lock：高位不一样也对得上同一把）
    table["NtLockFile"] = "8888888411"
    table["NtUnlockFile"] = "88884"
    # Wine 自己加的，和 NtReadFile 一样（dlls/ntdll/unix/loader.c 的 typeof）
    table["__wine_rpc_NtReadFile"] = table["NtReadFile"]
    entries = {}
    for path in ["dlls/ntdll/ntsyscalls.h", "dlls/win32u/win32syscalls.h"]:
        text = (source / path).read_text()
        # 64 位的那张表：每个参数 8 个字节
        for function, size in re.findall(r"SYSCALL_ENTRY\w*\(\s*0x\w+,\s*(\w+),\s*(\d+)\s*\)", re.split(r"define ALL_SYSCALLS\b", text)[1]):
            entries[function] = int(size) // 8
    for function, size in sorted(entries.items()):
        if function not in table:
            if size:
                problems.append(f"{function}：头文件里没有声明（{size} 个参数）")
            continue
        if size != len(table[function]):
            problems.append(f"{function}：头文件里 {len(table[function])} 个，调用表里 {size} 个")
    for one in problems:
        print(one, file=sys.stderr)
    print("# 每个系统调用的各个参数占几个字节，tools/base-round/widths.py 从 Wine 的头文件（LGPL-2.1-or-later）的声明生成，别手改")
    for function in sorted(table):
        if function in entries or function.startswith("NtGdiDdDDI"):
            print(f"{function}\t{table[function]}")


main()
