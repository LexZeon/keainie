// SPDX-License-Identifier: MIT
// 微软 Learn GetProcessGroupAffinity、GetNuma*。单组单节点时交叉比系统拓扑、掩码、可用物理内存。
#define _WIN32_WINNT 0x0601
#include <windows.h>
#include <stdio.h>

int main(void)
{
    HANDLE process = GetCurrentProcess();
    USHORT count = 0, groups[2] = {0xffff, 0x1234}, node = 42;
    ULONG highest = ~0u;
    PROCESSOR_NUMBER cpu = {0};
    GROUP_AFFINITY mask = {0};
    SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX info;
    DWORD size = sizeof(info);
    MEMORYSTATUSEX mem = {0};
    ULONGLONG bits = 0, bytes = 0;
    BOOL ok;

    SetLastError(0);
    ok = GetProcessGroupAffinity(process, &count, NULL);
    printf("group/size %d %u %lu\n", ok, count, GetLastError());
    count = 2;
    ok = GetProcessGroupAffinity(process, &count, groups);
    printf("group/read %d %u %u %x\n", ok, count, groups[0], groups[1]);
    count = 1;
    printf("group/bad %d\n", GetProcessGroupAffinity(NULL, &count, groups));
    ok = GetNumaHighestNodeNumber(&highest);
    printf("node/highest %d %lu\n", ok, highest);
    ok = GetLogicalProcessorInformationEx(RelationNumaNode, &info, &size);
    printf("node/mask %d\n", ok && GetNumaNodeProcessorMaskEx(0, &mask)
           && mask.Group == info.NumaNode.GroupMask.Group && mask.Mask
           && mask.Mask == info.NumaNode.GroupMask.Mask);
    printf("node/legacy %d\n", GetNumaNodeProcessorMask(0, &bits) && bits && bits == mask.Mask);
    ok = GetNumaProcessorNodeEx(&cpu, &node);
    printf("node/cpu %d %u\n", ok, node);
    cpu.Group = 0xffff;
    ok = GetNumaProcessorNodeEx(&cpu, &node);
    printf("node/bad %d %u\n", ok, node);
    mem.dwLength = sizeof(mem);
    if (!GlobalMemoryStatusEx(&mem)) return 1;
    printf("node/memory %d\n", GetNumaAvailableMemoryNode(0, &bytes) && bytes && bytes <= mem.ullTotalPhys);
    bytes = 0;
    printf("node/memoryEx %d\n", GetNumaAvailableMemoryNodeEx(0, &bytes) && bytes && bytes <= mem.ullTotalPhys);
    printf("node/missing %d %d\n", GetNumaNodeProcessorMaskEx(0xffff, &mask),
           GetNumaAvailableMemoryNodeEx(0xffff, &bytes));
    return 0;
}
