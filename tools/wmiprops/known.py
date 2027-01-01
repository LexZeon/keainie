#!/usr/bin/env python3
# SPDX-License-Identifier: MIT
"""把真 Windows 答的「每个 WMI 类有哪些属性、什么类型」写成 wbemprox 的 known.h。

用法：known.py > dlls/wbemprox/known.h，答案是 tools/nt-answers/twenty/wmiprops-*.windows-2025.txt（题 wmiprops.c）
属性名和类型是程序照着要的接口。值只有两种来源：同一行别的格（=列名、=列名/除数），或者对每台机器都一样的（下面 VALUES）。
没有值的格照真 Windows 答空（VT_NULL），不是「没有这个属性」。"""
import pathlib, re, sys

ANSWERS = pathlib.Path(__file__).resolve().parent.parent / "nt-answers/twenty"

COMMON = {'CreationClassName': '%class', 'SystemCreationClassName': 'Win32_ComputerSystem',
          'CSCreationClassName': 'Win32_ComputerSystem', 'OSCreationClassName': 'Win32_OperatingSystem',
          'SystemName': '%computer', 'CSName': '%computer'}
VALUES = {
 'Win32_Service': {'Caption': '=DisplayName', 'Status': 'OK'},
 'Win32_OperatingSystem': {'DataExecutionPrevention_32BitApplications': '-1', 'DataExecutionPrevention_Available': '-1',
    'DataExecutionPrevention_Drivers': '-1', 'DataExecutionPrevention_SupportPolicy': '2', 'Debug': '0', 'Description': '',
    'Distributed': '0', 'EncryptionLevel': '256', 'ForegroundApplicationBoost': '2', 'MaxNumberOfProcesses': '-1',
    'MaxProcessMemorySize': '137438953344', 'NumberOfLicensedUsers': '0', 'NumberOfUsers': '1', 'PortableOperatingSystem': '0',
    'SystemDevice': '=BootDevice'},
 'Win32_ComputerSystem': {'AdminPasswordStatus': '3', 'AutomaticManagedPagefile': '-1', 'AutomaticResetBootOption': '-1',
    'AutomaticResetCapability': '-1', 'BootROMSupported': '-1', 'BootupState': 'Normal boot', 'Caption': '=Name',
    'ChassisBootupState': '3', 'DNSHostName': '=Name', 'EnableDaylightSavingsTime': '-1', 'FrontPanelResetStatus': '3',
    'InfraredSupported': '0', 'KeyboardPasswordStatus': '3', 'NetworkServerModeEnabled': '-1', 'PartOfDomain': '0',
    'PauseAfterReset': '-1', 'PowerOnPasswordStatus': '3', 'PowerState': '0', 'PowerSupplyState': '3', 'ResetCapability': '1',
    'ResetCount': '-1', 'ResetLimit': '-1', 'Status': 'OK', 'SystemFamily': '=Model', 'ThermalState': '3', 'WakeUpType': '6',
    'Workgroup': '=Domain', 'PCSystemTypeEx': '=PCSystemType'},
 'Win32_Processor': {'Availability': '3', 'NumberOfEnabledCore': '=NumberOfCores', 'ThreadCount': '=NumberOfLogicalProcessors',
    'PowerManagementSupported': '0', 'Role': 'CPU', 'SecondLevelAddressTranslationExtensions': '0', 'SocketDesignation': 'None',
    'Status': 'OK', 'StatusInfo': '3', 'UpgradeMethod': '6', 'VirtualizationFirmwareEnabled': '0', 'VMMonitorModeExtensions': '0'},
 'Win32_BIOS': {'Caption': '=Name', 'PrimaryBIOS': '-1', 'SMBIOSPresent': '-1', 'SoftwareElementID': '=Name',
    'SoftwareElementState': '3', 'TargetOperatingSystem': '0'},
 'Win32_BaseBoard': {'Caption': 'Base Board', 'Description': 'Base Board', 'HostingBoard': '-1', 'HotSwappable': '0',
    'PoweredOn': '-1', 'Removable': '0', 'Replaceable': '0', 'RequiresDaughterBoard': '0', 'Status': 'OK'},
 'Win32_DiskDrive': {'BytesPerSector': '512', 'ConfigManagerErrorCode': '0', 'ConfigManagerUserConfig': '0',
    'Description': 'Disk drive', 'MediaLoaded': '-1', 'Name': '=DeviceID', 'SCSIBus': '0', 'SCSILogicalUnit': '0',
    'SCSIPort': '0', 'SCSITargetId': '=Index', 'SectorsPerTrack': '63', 'Status': 'OK', 'TotalCylinders': '=Size/8225280',
    'TotalHeads': '255', 'TotalSectors': '=Size/512', 'TotalTracks': '=Size/32256', 'TracksPerCylinder': '255'},
 'Win32_DiskPartition': {'BlockSize': '512', 'Caption': '=DeviceID', 'Description': 'Installable File System',
    'Name': '=DeviceID', 'NumberOfBlocks': '=Size/512', 'PrimaryPartition': '-1'},
 'Win32_LogicalDisk': {'Access': '0', 'Compressed': '0', 'MaximumComponentLength': '255', 'QuotasDisabled': '-1',
    'QuotasIncomplete': '0', 'QuotasRebuilding': '0', 'SupportsDiskQuotas': '0', 'SupportsFileBasedCompression': '0',
    'VolumeDirty': '0'},
 'CIM_LogicalDisk': {'Access': '0', 'Status': None},
 'Win32_Volume': {'Automount': '-1', 'BlockSize': '4096', 'BootVolume': '=SystemVolume', 'Compressed': '0', 'DirtyBitSet': '0',
    'IndexingEnabled': '0', 'MaximumFileNameLength': '255', 'Name': '=Caption', 'PageFilePresent': '=SystemVolume',
    'QuotasEnabled': '0', 'QuotasIncomplete': '0', 'QuotasRebuilding': '0', 'SupportsDiskQuotas': '0',
    'SupportsFileBasedCompression': '0'},
 'CIM_DataFile': {'Archive': '-1', 'Caption': '=Name', 'Compressed': '0', 'CreationClassName': 'CIM_LogicalFile',
    'Description': '=Name', 'Encrypted': '0', 'FSCreationClassName': 'Win32_FileSystem', 'FSName': 'NTFS', 'Hidden': '0',
    'InstallDate': '=CreationDate', 'Readable': '-1', 'Status': 'OK', 'System': '0', 'Writeable': '-1'},
 'Win32_Directory': {'Caption': '=Name', 'Compressed': '0', 'CreationClassName': 'CIM_LogicalFile', 'Description': '=Name',
    'Encrypted': '0', 'FileType': 'File Folder', 'FSCreationClassName': 'Win32_FileSystem', 'FSName': 'NTFS', 'Hidden': '0',
    'Readable': '-1', 'Status': 'OK', 'System': '0', 'Writeable': '-1'},
}

def read():
    classes, cur = {}, None
    lines = [line for part in ("classes1", "classes2", "classes3", "storage")
             for line in open(ANSWERS / f"wmiprops-{part}.windows-2025.txt", encoding="utf-8", errors="replace")]
    for line in lines:
        line = line.rstrip('\r\n')
        if m := re.match(r'class (\w+) 0$', line): cur = classes.setdefault(m[1], []); continue
        if not line.startswith('  '): cur = None; continue
        m = re.match(r'  (\w+) ([0-9a-f]+)(?: \S+)?$', line)
        if cur is not None and m and m[1] != 'method': cur.append((m[1], m[2]))
    return classes

def main():
    classes = read(); out = []; missing = []
    for name, props in classes.items():
        space = 'WBEMPROX_NAMESPACE_MS_WINDOWS_STORAGE' if name.startswith('MSFT_') else 'WBEMPROX_NAMESPACE_CIMV2'
        values = dict(VALUES.get(name, {})); parts = []
        for prop, kind in props:
            value = values.pop(prop, None) if prop in values else None if name in ('Win32_Volume',) else COMMON.get(prop)
            parts.append(f'{prop}:{kind}' + ('' if value is None else f':{value}'))
        missing += [f'{name}.{p}' for p, v in values.items() if v is not None]
        text, line, lines = '|'.join(parts) + '|', '', []
        for piece in re.findall(r'[^|]*\|', text):
            if len(line) + len(piece) > 105: lines.append(line); line = ''
            line += piece
        lines.append(line.rstrip('|') if line else '')
        body = '\n'.join(f'      "{l}"' for l in lines if l)
        out.append(f'    {{ {space}, L"{name}",\n{body} }},')
    if missing: sys.exit('真机没有这些格：' + ' '.join(missing))
    print("""/*
 * The properties each WMI class has on Windows
 *
 * Copyright 2027 the Keainie project
 *
 * This library is free software; you can redistribute it and/or
 * modify it under the terms of the GNU Lesser General Public
 * License as published by the Free Software Foundation; either
 * version 2.1 of the License, or (at your option) any later version.
 *
 * This library is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the GNU
 * Lesser General Public License for more details.
 *
 * You should have received a copy of the GNU Lesser General Public
 * License along with this library; if not, write to the Free Software
 * Foundation, Inc., 51 Franklin St, Fifth Floor, Boston, MA 02110-1301, USA
 */

/* Written by tools/wmiprops/known.py from the answers of Windows Server 2025; do not edit.
 * Each entry is name:type or name:type:value, the type a hexadecimal CIMTYPE. */
static const struct
{
    enum wbm_namespace ns;
    const WCHAR *name;
    const char *properties;
} known_classes[] =
{""")
    print('\n'.join(out)); print('};')

main()
