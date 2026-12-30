/* SPDX-License-Identifier: MIT
 * 「单题」（ADR 0130）：把一种系统调用的题编成什么都不导入的小 dll，底座还跑不起整个 probe.exe 时也能答题。
 * 题目和 probe.c 用同一份源码。被测的调用一律从 ntdll.dll 的入口进去；准备动作（造一个句柄）由跑它的人提供，不算题目。
 * 编译：answers.sh build-single <输出.dll> */
#include <windows.h>
#include <stdarg.h>
#include <string.h> /* q_read.h 用 memset、memcpy */

typedef LONG NTS;
#define CUR ((HANDLE)(LONG_PTR)-1)

typedef struct { union { NTS Status; void *Pointer; } u; ULONG_PTR Information; } IOSB;
typedef struct { USHORT Length, MaximumLength; WCHAR *Buffer; } USTR;
typedef struct { ULONG Length; HANDLE RootDirectory; USTR *ObjectName; ULONG Attributes; void *Sd, *Qos; } OATTR;
#define HEX(x) ((unsigned long long)(x))
#include "host.h"

static const struct host *host;
static NTS (NTAPI *pNtClose)(HANDLE);
static NTS (NTAPI *pNtWriteFile)(HANDLE, HANDLE, void *, void *, IOSB *, const void *, ULONG, LARGE_INTEGER *, ULONG *);
static NTS (NTAPI *pNtTerminateProcess)(HANDLE, NTS);
static NTS (NTAPI *pNtAllocateVirtualMemory)(HANDLE, void **, ULONG_PTR, SIZE_T *, ULONG, ULONG);
static NTS (NTAPI *pNtFreeVirtualMemory)(HANDLE, void **, SIZE_T *, ULONG);
static NTS (NTAPI *pNtProtectVirtualMemory)(HANDLE, void **, SIZE_T *, ULONG, ULONG *);
static NTS (NTAPI *pNtQueryVirtualMemory)(HANDLE, void *, int, void *, SIZE_T, SIZE_T *);
static NTS (NTAPI *pNtCreateSection)(HANDLE *, ULONG, void *, LARGE_INTEGER *, ULONG, ULONG, HANDLE);
static NTS (NTAPI *pNtMapViewOfSection)(HANDLE, HANDLE, void **, ULONG_PTR, SIZE_T, LARGE_INTEGER *, SIZE_T *, int, ULONG, ULONG);
static NTS (NTAPI *pNtUnmapViewOfSection)(HANDLE, void *);
static NTS (NTAPI *pNtQuerySection)(HANDLE, int, void *, SIZE_T, SIZE_T *);
static NTS (NTAPI *pNtOpenDirectoryObject)(HANDLE *, ULONG, OATTR *);
static NTS (NTAPI *pNtOpenSection)(HANDLE *, ULONG, OATTR *);
static NTS (NTAPI *pNtQueryInformationProcess)(HANDLE, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtOpenProcess)(HANDLE *, ULONG, OATTR *, void *);
static NTS (NTAPI *pNtReadVirtualMemory)(HANDLE, const void *, void *, SIZE_T, SIZE_T *);
static NTS (NTAPI *pNtQuerySystemInformation)(int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtQuerySystemTime)(LARGE_INTEGER *);
static NTS (NTAPI *pNtQueryPerformanceCounter)(LARGE_INTEGER *, LARGE_INTEGER *);
static NTS (NTAPI *pNtQueryInformationThread)(HANDLE, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtQueryInformationToken)(HANDLE, int, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtOpenProcessToken)(HANDLE, ACCESS_MASK, HANDLE *);
static NTS (NTAPI *pNtOpenProcessTokenEx)(HANDLE, ACCESS_MASK, ULONG, HANDLE *);
static NTS (NTAPI *pNtQueryVolumeInformationFile)(HANDLE, IOSB *, void *, ULONG, int);
static NTS (NTAPI *pNtQueryAttributesFile)(OATTR *, void *);
static NTS (NTAPI *pNtOpenFile)(HANDLE *, ACCESS_MASK, OATTR *, IOSB *, ULONG, ULONG);
static NTS (NTAPI *pNtCreateEvent)(HANDLE *, ACCESS_MASK, OATTR *, int, BOOLEAN);
static NTS (NTAPI *pNtDuplicateObject)(HANDLE, HANDLE, HANDLE, HANDLE *, ACCESS_MASK, ULONG, ULONG);
static NTS (NTAPI *pNtReadFile)(HANDLE, HANDLE, void *, void *, IOSB *, void *, ULONG, LARGE_INTEGER *, ULONG *);
static NTS (NTAPI *pNtCreateNamedPipeFile)(HANDLE *, ACCESS_MASK, OATTR *, IOSB *, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, ULONG, LARGE_INTEGER *);
static NTS (NTAPI *pNtCreateFile)(HANDLE *, ACCESS_MASK, OATTR *, IOSB *, LARGE_INTEGER *, ULONG, ULONG, ULONG, ULONG, void *, ULONG);
static NTS (NTAPI *pNtQueryInformationFile)(HANDLE, IOSB *, void *, ULONG, ULONG);
static NTS (NTAPI *pNtQueryDirectoryFile)(HANDLE, HANDLE, void *, void *, IOSB *, void *, ULONG, ULONG, BOOLEAN, USTR *, BOOLEAN);
static NTS (NTAPI *pNtWaitForSingleObject)(HANDLE, BOOLEAN, LARGE_INTEGER *);
static NTS (NTAPI *pNtFsControlFile)(HANDLE, HANDLE, void *, void *, IOSB *, ULONG, const void *, ULONG, void *, ULONG);
static NTS (NTAPI *pNtDelayExecution)(BOOLEAN, LARGE_INTEGER *);
static NTS (NTAPI *pNtQueryObject)(HANDLE, ULONG, void *, ULONG, ULONG *);
static NTS (NTAPI *pNtSetInformationObject)(HANDLE, ULONG, void *, ULONG);
static NTS (NTAPI *pNtOpenSymbolicLinkObject)(HANDLE *, ACCESS_MASK, OATTR *);
static NTS (NTAPI *pNtQuerySymbolicLinkObject)(HANDLE, USTR *, ULONG *);
static NTS (NTAPI *pNtSetInformationFile)(HANDLE, IOSB *, void *, ULONG, ULONG);
static int (__cdecl *p_vsnprintf)(char *, size_t, const char *, va_list);

static void say(const char *question, const char *format, ...)
{
    char text[256]; va_list args;
    va_start(args, format);
    p_vsnprintf(text, sizeof(text) - 1, format, args);
    va_end(args);
    text[sizeof(text) - 1] = 0;
    host->answer(question, text);
}
#define SAY(question, ...) say(question, __VA_ARGS__)
static void st(const char *question, NTS s) { say(question, "%08lX", CODE(s)); }
static HANDLE new_handle(void) { return host->new_handle(); }
static void protect_handle(HANDLE h, int on) { host->protect_handle(h, on); }
static int handle_is_open(HANDLE h) { return host->handle_is_open(h); }

static int event_is_set(HANDLE h) { return host->event_is_set(h); }
static HANDLE weaker_handle(HANDLE h, ULONG access) { return host->weaker_handle(h, access); }
static void set_file(const char *text) { host->set_file(text); }
static HANDLE open_file(ULONG access, int keeps_position) { return host->open_file(access, keeps_position); }
static const char *file_text(void) { return host->file_text(); }
static LONGLONG file_position(HANDLE h) { return host->file_position(h); }

static HANDLE open_pipe(void) { return host->open_pipe(); }
static HANDLE pipe_reader(void) { return host->pipe_reader(); }
static const char *pipe_text(void) { return host->pipe_text(); }
static HANDLE open_console(void) { return host->open_console(); }
static const char *console_text(HANDLE h) { return host->console_text(h); }
static const char *half_readable(void) { return host->half_readable(); }
static HANDLE new_image(const void *bytes, ULONG n, ULONG access) { return host->new_image(bytes, n, access); }

#include "q_close.h"
#include "q_memory.h"
#include "q_write.h"
#include "q_section.h"
#include "q_image.h"
static HANDLE start_child(int what) { return host->start_child(what); }
static ULONG exit_code(HANDLE process) { return host->exit_code(process); }
static void rest(void) { host->rest(); }
static HANDLE start_thread(void) { return host->start_thread(); }
static ULONG thread_exit_code(HANDLE thread) { return host->thread_exit_code(thread); }
#include "q_terminate.h"
static const char *named_objects(void) { return host->named_objects(); }
static HANDLE named_section(const char *name) { return host->named_section(name); }
static HANDLE named_event(const char *name) { return host->named_event(name); }
#include "q_names.h"
/* 名字空间的两种调用用到时才取：底座的测试还没准备它们的时候，别的题照样能答 */
static void names_directory(void)
{
    if ((pNtOpenDirectoryObject = host->ntdll("NtOpenDirectoryObject"))) q_directory();
}
static void names_section(void)
{
    if ((pNtOpenDirectoryObject = host->ntdll("NtOpenDirectoryObject")) && (pNtOpenSection = host->ntdll("NtOpenSection"))) q_open_section();
}
#include "q_event.h"
static void event_info(void)
{
    if ((pNtOpenDirectoryObject = host->ntdll("NtOpenDirectoryObject")) && (pNtCreateEvent = host->ntdll("NtCreateEvent"))) q_event();
}
static void process_facts(ULONG_PTR *facts) { host->process_facts(facts); }
static void system_facts(ULONG_PTR *facts) { host->system_facts(facts); }
static LONGLONG file_time(void) { return host->file_time(); }
static void wait_ms(ULONG ms) { host->wait_ms(ms); }
#include "q_info.h"
#include "q_process.h" /* 列进程跟着 info_system 答 */
/* 同上，用到时才取 */
static void info_process(void)
{
    if ((pNtQueryInformationProcess = host->ntdll("NtQueryInformationProcess"))) q_process_info();
}
static void info_system(void)
{
    if ((pNtQuerySystemInformation = host->ntdll("NtQuerySystemInformation"))) q_system_info();
    pNtReadVirtualMemory = host->ntdll("NtReadVirtualMemory");
    if (pNtQuerySystemInformation && pNtReadVirtualMemory && (pNtQueryInformationProcess = host->ntdll("NtQueryInformationProcess"))) q_process_list();
}
static void info_time(void)
{
    pNtQueryPerformanceCounter = host->ntdll("NtQueryPerformanceCounter"); /* 看时间的两种一起答 */
    if ((pNtQuerySystemTime = host->ntdll("NtQuerySystemTime"))) q_system_time();
}
static ULONG_PTR thread_start_address(void) { return host->thread_start_address(); }
static void end_thread(HANDLE thread) { host->end_thread(thread); }
static ULONG_PTR exe_entry(void) { return host->exe_entry(); }
#include "q_thread.h"
static void thread_info(void)
{
    if ((pNtQueryInformationThread = host->ntdll("NtQueryInformationThread"))) q_thread_info();
}
#include "q_dup.h"
static void dup_info(void)
{
    if ((pNtDuplicateObject = host->ntdll("NtDuplicateObject")) && (pNtCreateEvent = host->ntdll("NtCreateEvent")) &&
        (pNtQueryInformationProcess = host->ntdll("NtQueryInformationProcess")) &&
        (pNtQueryInformationThread = host->ntdll("NtQueryInformationThread")))
        q_dup();
}
#include "q_read.h"
static void read_info(void)
{
    if ((pNtReadFile = host->ntdll("NtReadFile"))) q_read();
}
#include "q_pipe.h"
static void pipe_info(void)
{
    if ((pNtCreateNamedPipeFile = host->ntdll("NtCreateNamedPipeFile")) && (pNtOpenFile = host->ntdll("NtOpenFile")) &&
        (pNtReadFile = host->ntdll("NtReadFile")))
        q_pipe();
}
#include "q_position.h"
static void position_query_info(void)
{
    if ((pNtQueryInformationFile = host->ntdll("NtQueryInformationFile")) && (pNtReadFile = host->ntdll("NtReadFile"))) q_position_query();
}
static void position_set_info(void)
{
    if ((pNtSetInformationFile = host->ntdll("NtSetInformationFile")) && (pNtReadFile = host->ntdll("NtReadFile"))) q_position_set();
}
#include "q_wait.h"
static void wait_info(void)
{
    if ((pNtWaitForSingleObject = host->ntdll("NtWaitForSingleObject")) && (pNtCreateEvent = host->ntdll("NtCreateEvent")) &&
        (pNtReadFile = host->ntdll("NtReadFile")) && (pNtOpenDirectoryObject = host->ntdll("NtOpenDirectoryObject")))
        q_wait();
}
#include "q_delay.h"
static void delay_info(void)
{
    if ((pNtDelayExecution = host->ntdll("NtDelayExecution")) && (pNtQuerySystemTime = host->ntdll("NtQuerySystemTime"))) q_delay();
}
#include "q_object.h"
static int object_ready(void)
{
    return (pNtQueryObject = host->ntdll("NtQueryObject")) && (pNtSetInformationObject = host->ntdll("NtSetInformationObject")) &&
           (pNtCreateEvent = host->ntdll("NtCreateEvent")) && (pNtDuplicateObject = host->ntdll("NtDuplicateObject"));
}
static void object_query_info(void) { if (object_ready()) q_object_query(); }
static void object_set_info(void) { if (object_ready()) q_object_set(); }
#include "q_link.h"
static void link_info(void)
{
    if ((pNtOpenSymbolicLinkObject = host->ntdll("NtOpenSymbolicLinkObject")) &&
        (pNtQuerySymbolicLinkObject = host->ntdll("NtQuerySymbolicLinkObject")) &&
        (pNtOpenDirectoryObject = host->ntdll("NtOpenDirectoryObject")) && (pNtCreateEvent = host->ntdll("NtCreateEvent")))
        q_link();
}
#include "q_fsctl.h"
static void fsctl_info(void)
{
    if ((pNtFsControlFile = host->ntdll("NtFsControlFile")) && (pNtReadFile = host->ntdll("NtReadFile"))) q_fsctl();
}
static HANDLE process_token(ULONG access) { return host->process_token(access); }
#include "q_token.h"
static void token_info(void)
{
    if ((pNtQueryInformationToken = host->ntdll("NtQueryInformationToken"))) q_token();
}
static void token_open_info(void)
{
    if ((pNtOpenProcessToken = host->ntdll("NtOpenProcessToken")) && (pNtOpenProcessTokenEx = host->ntdll("NtOpenProcessTokenEx")) &&
        (pNtQueryInformationToken = host->ntdll("NtQueryInformationToken")))
        q_token_open();
}
static HANDLE open_nul(void) { return host->open_nul(); }
static const char *test_path(void) { return host->test_path(); }
#include "q_volume.h"
static void volume_info(void)
{
    if ((pNtQueryVolumeInformationFile = host->ntdll("NtQueryVolumeInformationFile"))) q_volume();
}
#include "q_attributes.h"
static void attributes_info(void)
{
    if ((pNtQueryAttributesFile = host->ntdll("NtQueryAttributesFile"))) q_attributes();
}
#include "q_create.h"
static void create_info(void)
{
    if ((pNtCreateFile = host->ntdll("NtCreateFile"))) q_create();
}
#include "q_listdir.h"
static void listdir_info(void)
{
    pNtQueryInformationFile = host->ntdll("NtQueryInformationFile");
    pNtCreateFile = host->ntdll("NtCreateFile");
    /* q_listdir.h 的 ld_quota 还要建、开管道。单独问目录时，不能靠前一组题留下的指针。 */
    if ((pNtQueryDirectoryFile = host->ntdll("NtQueryDirectoryFile")) && pNtQueryInformationFile && pNtCreateFile &&
        (pNtCreateNamedPipeFile = host->ntdll("NtCreateNamedPipeFile")) && (pNtOpenFile = host->ntdll("NtOpenFile")))
        q_listdir();
}
#include "q_open.h"
static void open_info(void)
{
    pNtQueryAttributesFile = host->ntdll("NtQueryAttributesFile");
    pNtQueryVolumeInformationFile = host->ntdll("NtQueryVolumeInformationFile");
    if ((pNtOpenFile = host->ntdll("NtOpenFile")) && pNtQueryAttributesFile && pNtQueryVolumeInformationFile) q_open();
}
static void process_info(void)
{
    pNtQueryInformationProcess = host->ntdll("NtQueryInformationProcess");
    pNtReadVirtualMemory = host->ntdll("NtReadVirtualMemory");
    if ((pNtOpenProcess = host->ntdll("NtOpenProcess")) && pNtQueryInformationProcess && pNtReadVirtualMemory) q_process();
}
#include "start.h"

static int prepare(const struct host *h)
{
    host = h;
    if (!(p_vsnprintf = h->ntdll("_vsnprintf"))) return 0;
#define GET(f) do { if (!(p##f = h->ntdll(#f))) return 0; } while (0)
    GET(NtClose); GET(NtWriteFile); GET(NtTerminateProcess);
    GET(NtAllocateVirtualMemory); GET(NtFreeVirtualMemory); GET(NtProtectVirtualMemory); GET(NtQueryVirtualMemory);
    GET(NtCreateSection); GET(NtMapViewOfSection); GET(NtUnmapViewOfSection); GET(NtQuerySection);
    return 1;
}

/* 查底座造的启动参数 */
__declspec(dllexport) int WINAPI run_start(const struct host *h, const BYTE *peb, const struct start_facts *f)
{
    if (!prepare(h)) return 1;
    look_at_start(peb, f);
    return 0;
}

/* 子进程里调用这个。正常不会返回 */
__declspec(dllexport) int WINAPI run_child(const struct host *h, int what) { return prepare(h) ? child(what) : 1; }

/* 返回 0 是答完了；1 是 ntdll.dll 里少了要用的函数，或者没有这种调用的题 */
__declspec(dllexport) int WINAPI run(const struct host *h, const char *call)
{
    static const struct { const char *call; void (*ask)(void); } all[] = { { "NtClose", q_close }, { "NtWriteFile", q_write },
                                                                      { "NtTerminateProcess", q_terminate },
                                                                      { "NtAllocateVirtualMemory", q_memory }, /* 四种调用一起答 */
                                                                      { "NtCreateSection", q_sections }, /* 同上 */
                                                                      { "NtMapViewOfSection", q_images }, /* 映射 exe、dll，也在这几种调用里 */
                                                                      { "NtOpenDirectoryObject", names_directory },
                                                                      { "NtOpenSection", names_section },
                                                                      { "NtQueryInformationProcess", info_process },
                                                                      { "NtQuerySystemInformation", info_system },
                                                                      { "NtQuerySystemTime", info_time },
                                                                      { "NtQueryInformationThread", thread_info },
                                                                      { "NtQueryInformationToken", token_info },
                                                                      { "NtOpenProcessToken", token_open_info },
                                                                      { "NtQueryVolumeInformationFile", volume_info },
                                                                      { "NtQueryAttributesFile", attributes_info },
                                                                      { "NtOpenFile", open_info },
                                                                      { "NtCreateFile", create_info },
                                                                      { "NtCreateEvent", event_info },
                                                                      { "NtDuplicateObject", dup_info },
                                                                      { "NtReadFile", read_info },
                                                                      { "NtCreateNamedPipeFile", pipe_info },
                                                                      { "NtQueryInformationFile", position_query_info },
                                                                      { "NtSetInformationFile", position_set_info },
                                                                      { "NtQueryDirectoryFile", listdir_info },
                                                                      { "NtWaitForSingleObject", wait_info },
                                                                      { "NtFsControlFile", fsctl_info },
                                                                      { "NtDelayExecution", delay_info },
                                                                      { "NtQueryObject", object_query_info },
                                                                      { "NtSetInformationObject", object_set_info },
                                                                      { "NtOpenSymbolicLinkObject", link_info },
                                                                      { "NtOpenProcess", process_info } }; /* 读进程的内存一起答 */
    unsigned i; const char *a, *b;

    if (!prepare(h)) return 1;
    for (i = 0; i < ARRAYSIZE(all); i++) {
        for (a = all[i].call, b = call; *a && *a == *b; a++, b++) continue;
        if (*a == *b) { all[i].ask(); return 0; }
    }
    return 1;
}
