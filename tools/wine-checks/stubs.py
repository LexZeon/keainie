#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""扫打过补丁的 Wine 源码。标准输出是逐项表，标准错误是各档候选数。"""
from collections import Counter
from pathlib import Path
import re
import sys

PRIORITY = """kernelbase user32 shell32 shlwapi advapi32 ole32 setupapi cfgmgr32
              powrprof wtsapi32 netapi32 iphlpapi kernel32 shcore""".split()
# 微软 Learn 对应函数页。普通桌面程序会问的拓扑、时区、文件、输入、
# 外壳、组件、设备、电源、会话和网络查询。A/W 同档。其余条目先按调用面排队。
COMMON = set("""
GetProcessGroupAffinity GetNumaHighestNodeNumber GetNumaNodeProcessorMask
GetNumaNodeProcessorMaskEx GetNumaAvailableMemoryNode GetNumaAvailableMemoryNodeEx
GetNumaProcessorNodeEx SystemTimeToTzSpecificLocalTimeEx TzSpecificLocalTimeToSystemTimeEx
GetProcessWorkingSetSizeEx GetSystemFileCacheSize GetSystemCpuSetInformation
GetThreadSelectedCpuSets GetProcessDefaultCpuSets FindFirstFileName FindNextFileName
FindFirstStream FindNextStream GetFileInformationByHandleEx
GetPointerDevices GetPointerDeviceRects GetPointerPenInfo GetPointerTouchInfo
GetDisplayAutoRotationPreferences SetDisplayAutoRotationPreferences GetCurrentHwProfile GetAutoRotationState GetWindowDisplayAffinity
SHGetPropertyStoreFromParsingName SHGetPropertyStoreFromIDList SHGetPropertyStoreForWindow
SHGetKnownFolderItem SHGetKnownFolderIDList SHGetStockIconInfo SHCreateItemFromParsingName
SHCreateItemWithParent SHCreateDataObject SHRegSetPath SHCreateStreamOnFileEx UrlFixup AssocGetPerceivedType RegGetValue RegGetKeySecurity
OleGetIconOfClass OleGetIconOfFile CoGetApartmentType CoGetContextToken CoGetObjectContext CoGetCurrentLogicalThreadId
SetupDiGetDeviceInfoListClass SetupDiGetSelectedDevice CM_Get_Device_ID_Size_Ex
CM_Get_Child CM_Get_Child_Ex CM_Get_Sibling CM_Get_Sibling_Ex
SetupDiSetSelectedDevice CM_Get_Device_ID_Ex CM_Get_Version_Ex CM_Get_Parent CM_Get_Parent_Ex CM_Get_DevNode_Status CM_Get_DevNode_Status_Ex
PowerGetActiveScheme PowerEnumerate PowerReadFriendlyName PowerDeterminePlatformRole
PowerDeterminePlatformRoleEx WTSQuerySessionInformation WTSEnumerateSessions WTSEnumerateSessionsEx
WTSRegisterSessionNotification WTSUnRegisterSessionNotification
WTSRegisterSessionNotificationEx WTSUnRegisterSessionNotificationEx NetGetJoinInformation
NetWkstaGetInfo NetUserGetInfo GetAdaptersAddresses GetIfTable2 GetIpForwardTable2
ParseNetworkString GetIpNetTable2 GetBestRoute2 GetNetworkConnectivityHint GetUnicastIpAddressTable
""".split())
SPEC = re.compile(r'^\s*(@|\d+)\s+(stub|stdcall|cdecl|varargs|thiscall|fastcall|pascal|extern)\s+'
                  r'((?:-\S+\s+)*)([^\s(]+)(?:\s*\([^)]*\))?(?:\s+(\S+))?')
# 保留换行，便于追到提示那一行。字符串中的注释符不截断。
TOKEN = re.compile(r'"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])*\'|/\*.*?\*/|//[^\n]*', re.S)
FUNC = re.compile(r'^\w[\w* \t\n]*?\b(\w+)\s*\([^;{}]*\)\s*\{([^{}]*?|.*?^)\}', re.M | re.S)
HINT = re.compile(r'\b(?:FIXME|ERR|WARN|TRACE|MESSAGE)(?:_\w+\([^)]*\))?\s*\([^;]*?'
                  r'\b(?:stub(?:bed)?|not (?:yet )?(?:implemented|supported)|unimplemented)\b', re.I)
LOG = re.compile(r'\b(?:FIXME|ERR|WARN|TRACE|MESSAGE)\s*\([^;]*;')
ERROR = re.compile(r'(?:SetLastError\s*\(\s*(\w+)\s*\)\s*;\s*)?return\s+'
                   r'(FALSE|NULL|0|-1|INVALID_HANDLE_VALUE|HRESULT_FROM_WIN32\s*\(\s*ERROR_\w+\s*\)|'
                   r'(?:E_|ERROR_|STATUS_|CR_|RPC_E_|NERR_|WSAE|DSERR_|D3DERR_|DDERR_|APPMODEL_ERROR_)\w+)\s*;')


def bodies(directory):
    result = {}
    for path in sorted(directory.glob('*.c')):
        code = TOKEN.sub(lambda m: '\n' * m[0].count('\n') if m[0].startswith('/') else m[0],
                         path.read_text(errors='replace'))
        for match in FUNC.finditer(code):
            name, body = match.groups()
            hint = HINT.search(body)
            stripped = LOG.sub('', body).strip()
            fail = ERROR.fullmatch(stripped)
            if fail and fail[2] not in ('ERROR_SUCCESS', 'STATUS_SUCCESS', 'CR_SUCCESS', 'NERR_Success'):
                value = re.sub(r'\s+', '', fail[1] or fail[2])
                if value in ('NULL', 'FALSE', '0', '-1', 'INVALID_HANDLE_VALUE') and not hint:
                    # 无日志的 0 也可能是合法结果，留给人工核对。
                    reason = '常量待核 ' + value
                else:
                    reason = '固定返回 ' + value
            elif hint:
                partial = re.search(r'\b(if|switch|for|while)\b|semi[- ]|partial', body, re.I)
                reason = '部分提示' if partial else '直接提示'
            elif 'FIXME' in body and re.fullmatch(r'(return\s+(TRUE|S_OK|ERROR_SUCCESS|NERR_Success)\s*;)?', stripped):
                reason = '空实现提示'
            elif re.search(r'\b(E_NOTIMPL|ERROR_CALL_NOT_IMPLEMENTED|STATUS_NOT_IMPLEMENTED)\b', body):
                reason = '部分提示'
            else:
                continue
            pos = match.start(2) + hint.start() if hint else match.start()
            result[name] = (reason, path.name + ':' + str(code.count('\n', 0, pos) + 1))
    return result


def scan(root):
    found, links, ordinal_only = {}, {}, set()
    specs = sorted((root / 'dlls').glob('*/*.spec'))
    modules = {path.stem.lower(): path.stem for path in specs}
    for spec in specs:
        module = spec.stem
        impl = bodies(spec.parent)
        makefile = (spec.parent / 'Makefile.in').read_text().replace('\\\n', ' ')
        imports = re.findall(r'^IMPORTS[ \t]*=(.*)', makefile, re.M)
        for line, raw in enumerate(spec.read_text(errors='replace').splitlines(), 1):
            m = SPEC.match(raw.split('#', 1)[0])
            if not m:
                continue
            ordinal, kind, flags, name, dest = m.groups()
            if name == '@' or '-noname' in flags:
                key = (module, '#' + ordinal + ('' if name == '@' else '（' + name + '）'))
                ordinal_only.add(key)
            else:
                key = (module, name)
            if kind == 'stub':
                found[key] = ('导出桩', spec.name + ':' + str(line))
            elif dest and '.' in dest:
                dll, symbol = dest.rsplit('.', 1)
                links[key] = [(modules.get(dll.lower(), dll), symbol)]
            elif '-import' in flags:
                links[key] = [(modules.get(dll.lower(), dll), dest or name) for dll in ' '.join(imports).split()]
            elif (dest or name) in impl:
                found[key] = impl[dest or name]
    # 转发和导入是另一个调用入口，按库、导出名各记一次。
    while True:
        n = len(found)
        for key, targets in links.items():
            if key in found:
                continue
            for target in targets:
                if target in found:
                    kind, loc = found[target]
                    found[key] = (kind, loc if '/' in loc else target[0] + '/' + loc)
                    break
        if len(found) == n:
            return found, ordinal_only


def tier(dll, name):
    if dll in PRIORITY and (name in COMMON or (name[-1:] in ('A', 'W') and name[:-1] in COMMON)):
        return 1
    if name.startswith(('#', '?', '_', 'Nt', 'Zw', 'Internal', 'Base', 'Nls', 'Rtl', 'Ldr', 'Wow64',
                        'I_', 'Netp', 'RxNet', 'Nl', 'Nhp', 'CPNat', 'NetRpl', 'NetRepl', 'Wmi', 'Elf')):
        return 3
    if dll in PRIORITY or name.startswith(('Get', 'Set', 'Is', 'Enum', 'Query', 'Create', 'Open',
                                           'Read', 'Find', 'Register', 'Load', 'SH', 'Co', 'Path')):
        return 2
    return 3


# 固定报错有时就是所需行为。只有命中对应实现特征才排除，导出桩仍计待核。
RETIRED = set("NetAlertRaise NetAlertRaiseEx NetMessageBufferSend NetMessageNameAdd NetMessageNameDel "
              "NetMessageNameEnum NetMessageNameGetInfo".split())


# 微软 appmodel.h 的八个入口，普通桌面进程无包标识。仅在这个前提下核对。
NO_PACKAGE = set("GetCurrentPackageFamilyName GetCurrentPackageFullName GetCurrentPackageId "
                 "GetCurrentPackageInfo GetCurrentPackagePath GetPackageFamilyName GetPackageFullName".split())


RESOURCE_QUERIES = set("CM_Get_First_Log_Conf CM_Get_Next_Log_Conf CM_Get_Log_Conf_Priority "
                       "CM_Get_Next_Res_Des CM_Get_Res_Des_Data_Size CM_Get_Res_Des_Data".split())


def disposition(dll, name, reason):
    if (dll in ('setupapi', 'cfgmgr32') and name.removesuffix('_Ex') in RESOURCE_QUERIES
            and reason == '固定返回 CR_CALL_NOT_IMPLEMENTED'):
        return '待核 0637 仅错误返回'
    if dll in ('kernelbase', 'kernel32'):
        if name in NO_PACKAGE and reason == '固定返回 APPMODEL_ERROR_NO_PACKAGE':
            return '已核 未打包'
        if name == 'GetCurrentApplicationUserModelId' and reason == '固定返回 APPMODEL_ERROR_NO_APPLICATION':
            return '已核 未打包'
    if dll == 'netapi32' and name in RETIRED and reason == '固定返回 ERROR_NOT_SUPPORTED':
        return '已核 0619'
    if dll in ('advapi32', 'kernelbase', 'kernel32') and name == 'RegLoadMUIStringA' and reason == '固定返回 ERROR_CALL_NOT_IMPLEMENTED':
        return '已核 Learn'
    # pointers/windows-2025.txt，第 1～59 行和历史查询。复核用 stubpointer.c。
    if dll == 'user32':
        if name in ('GetPointerPenInfo', 'GetPointerTouchInfo', 'GetPointerInfo',
                    'GetPointerTouchInfoHistory', 'GetRawPointerDeviceData') and reason == '固定返回 ERROR_INVALID_PARAMETER':
            return '已核 无触控'
        if name in ('GetPointerDevices', 'GetPointerType') and reason == '部分提示':
            return '已核 无触控'
        if name == 'GetPointerDeviceProperties' and reason == '直接提示':
            return '已核 无触控'
    return '待核'


def rows(root):
    found, ordinal_only = scan(root)
    for key, (reason, loc) in found.items():
        dll, name = key
        rank = 3 if key in ordinal_only else tier(dll, name)
        yield rank, dll, name, reason, loc, disposition(dll, name, reason)


def compare(before, after):
    """只比线索、分档和处置，原文件行号变化不单算。"""
    def entries(path):
        result = {}
        with path.open(encoding='utf-8') as table:
            next(table)
            for line in table:
                rank, dll, name, reason, _, state = line.rstrip('\n').split('\t')
                result[dll, name] = (rank, reason, state)
        return result

    old, new = entries(before), entries(after)
    print('库\t导出\t原档\t原依据\t原状态\t现档\t现依据\t现状态')
    for key in sorted(old.keys() | new.keys()):
        if old.get(key) != new.get(key):
            absent = ('—', '未命中', '—')
            print(*key, *old.get(key, absent), *new.get(key, absent), sep='\t')


def main():
    if len(sys.argv) == 4 and sys.argv[1] == '--diff':
        compare(Path(sys.argv[2]), Path(sys.argv[3]))
        return
    if len(sys.argv) != 2 or not (Path(sys.argv[1]) / 'dlls').is_dir():
        sys.exit('用法：python3 tools/wine-checks/stubs.py wine/src')
    counts = Counter()
    print('档\t库\t导出\t依据\t位置\t状态')
    for row in sorted(rows(Path(sys.argv[1]))):
        rank, dll, name, reason, loc, state = row
        counts[rank, reason.split()[0] if state.startswith('待核') else '已核'] += 1
        print(*row, sep='\t')
    for rank in (1, 2, 3):
        detail = {k: v for (i, k), v in counts.items() if i == rank}
        print(rank, '待核', sum(detail.values()) - detail.get('已核', 0), detail, file=sys.stderr)


if __name__ == '__main__':
    main()
