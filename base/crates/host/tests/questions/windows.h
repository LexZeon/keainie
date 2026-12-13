/* SPDX-License-Identifier: LGPL-2.1-or-later
 * 把 tools/nt-answers 的「单题」编成 Mac 程序用的替身，只有题目用到的几样。
 * 类型和常量照微软公开文档「Windows Data Types」「File Access Rights Constants」「Generic Access Rights」
 * 「Process Security and Access Rights」。 */
#include <stddef.h>
#include <stdint.h>
typedef int32_t LONG;
typedef uint32_t ULONG;
typedef uint8_t BOOLEAN;
/* 文档「Windows Data Types」 */
#define FALSE 0
#define TRUE 1
typedef uint8_t BYTE;
typedef uint16_t USHORT;
typedef uint16_t WCHAR;
typedef int64_t LONGLONG;
typedef intptr_t LONG_PTR;
typedef uintptr_t ULONG_PTR;
typedef uintptr_t SIZE_T;
typedef void *HANDLE;
typedef ULONG ACCESS_MASK;
typedef union { LONGLONG QuadPart; } LARGE_INTEGER;
#define GENERIC_READ 0x80000000u
#define GENERIC_WRITE 0x40000000u
#define SYNCHRONIZE 0x00100000u
#define FILE_WRITE_DATA 0x2u
#define FILE_APPEND_DATA 0x4u
#define FILE_LIST_DIRECTORY 0x1u
/* 文档「File Access Rights Constants」 */
#define FILE_READ_ATTRIBUTES 0x80u
/* 文档「Standard Access Rights」 */
#define DELETE 0x00010000u
#define GENERIC_EXECUTE 0x20000000u
#define GENERIC_ALL 0x10000000u
#define MAXIMUM_ALLOWED 0x02000000u
#define PROCESS_TERMINATE 0x1u
#define PROCESS_VM_OPERATION 0x8u
#define PROCESS_QUERY_INFORMATION 0x400u
#define PROCESS_QUERY_LIMITED_INFORMATION 0x1000u
/* 文档「VirtualAlloc」「VirtualFree」「Memory Protection Constants」「MEMORY_BASIC_INFORMATION」 */
#define MEM_COMMIT 0x1000u
#define MEM_RESERVE 0x2000u
#define MEM_DECOMMIT 0x4000u
#define MEM_RELEASE 0x8000u
#define MEM_RESET 0x80000u
#define MEM_TOP_DOWN 0x100000u
#define PAGE_NOACCESS 0x1u
#define PAGE_READONLY 0x2u
#define PAGE_READWRITE 0x4u
#define PAGE_WRITECOPY 0x8u
#define PAGE_EXECUTE 0x10u
#define PAGE_EXECUTE_READ 0x20u
#define PAGE_EXECUTE_READWRITE 0x40u
#define PAGE_EXECUTE_WRITECOPY 0x80u
#define PAGE_GUARD 0x100u
#define PAGE_NOCACHE 0x200u
#define PAGE_WRITECOMBINE 0x400u
/* 文档「CreateFileMapping」「File-Mapping Security and Access Rights」 */
#define SECTION_QUERY 0x1u
#define SECTION_MAP_WRITE 0x2u
#define SECTION_MAP_READ 0x4u
#define SECTION_MAP_EXECUTE 0x8u
#define SECTION_ALL_ACCESS 0xf001fu
#define SEC_IMAGE 0x1000000u
#define SEC_RESERVE 0x4000000u
#define SEC_COMMIT 0x8000000u
typedef struct {
    void *BaseAddress, *AllocationBase;
    ULONG AllocationProtect;
    USHORT PartitionId;
    SIZE_T RegionSize;
    ULONG State, Protect, Type;
} MEMORY_BASIC_INFORMATION;
#define ARRAYSIZE(a) (sizeof(a) / sizeof((a)[0]))
/* 题目和跑它的人之间用 Windows 的调用约定。arm64 上两边一样，不用写 */
#ifdef __x86_64__
#define WINAPI __attribute__((ms_abi))
#else
#define WINAPI
#endif
#define NTAPI WINAPI
#define __cdecl
#define __declspec(x) __attribute__((visibility("default")))
