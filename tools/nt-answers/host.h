/* SPDX-License-Identifier: MIT
 * 「单题」的小 dll（single.c）向跑它的人要的东西（ADR 0130）。跑它的人有两个：真 Windows 上的 probe.c，和底座。
 * 除了 ntdll 和 answer，都是不算题目的准备动作，或者从旁边看一眼结果。 */
/* 状态码打成 8 位十六进制。底座的测试把题目编成 Mac 程序，那里 unsigned long 是 8 字节，所以先转成 32 位 */
#define CODE(s) ((unsigned long)(ULONG)(s))

/* 放结构的缓冲区要按 8 对齐：结构里有 LARGE_INTEGER 时，32 位程序（WoW64）拿到 8n+4 的缓冲区，Windows 会另找一块对齐的来回抄，
   长度 0 时答 C0000017、抄回来时把结构后面的字节都写成 0。栈上的 BYTE 数组只保证 4，答案就看编译器了（顾问在一台 Windows 11
   桌面机上用 MSVC 编的 32 位探针找到的，ADR 0200「后来」）。故意不对齐的题另写。 */
#ifdef _MSC_VER
#define ALIGN8 __declspec(align(8))
#else
#define ALIGN8 __attribute__((aligned(8)))
#endif

struct host {
    void *(WINAPI *ntdll)(const char *name); /* 查 ntdll.dll 的导出 */
    void (WINAPI *answer)(const char *question, const char *answer);
    HANDLE (WINAPI *new_handle)(void); /* 一个没触发的手动重置事件 */
    void (WINAPI *protect_handle)(HANDLE, int on);
    int (WINAPI *handle_is_open)(HANDLE);
    int (WINAPI *event_is_set)(HANDLE);
    HANDLE (WINAPI *weaker_handle)(HANDLE, ULONG access); /* 同一个对象再开一个句柄，只准这些操作 */
    void (WINAPI *set_file)(const char *text); /* 把测试文件的内容换成这些 */
    HANDLE (WINAPI *open_file)(ULONG access, int keeps_position); /* 打开测试文件；第二个是要不要 FILE_SYNCHRONOUS_IO_NONALERT */
    const char *(WINAPI *file_text)(void); /* 测试文件现在的内容，0 写成点 */
    LONGLONG (WINAPI *file_position)(HANDLE);
    HANDLE (WINAPI *start_child)(int what); /* 开一个子进程，让它调用 q_terminate.h 的 child(what) */
    ULONG (WINAPI *exit_code)(HANDLE process); /* 等子进程结束 */
    void (WINAPI *rest)(void); /* 停在这里，等着被结束 */
    HANDLE (WINAPI *start_thread)(void); /* 开一条停着不动的线程 */
    ULONG (WINAPI *thread_exit_code)(HANDLE); /* 等线程结束 */
    HANDLE (WINAPI *open_pipe)(void); /* 开一根新管道，给写的一端；读的一端自己留着 */
    HANDLE (WINAPI *pipe_reader)(void);
    const char *(WINAPI *pipe_text)(void); /* 把管道里现在有的都读出来 */
    HANDLE (WINAPI *open_console)(void); /* 一块空的控制台画面，能读能写 */
    const char *(WINAPI *console_text)(HANDLE); /* 画面第一行的字 */
    const char *(WINAPI *half_readable)(void); /* 8 个字节，只有前 4 个（half）能读，后面的内存不存在 */
    HANDLE (WINAPI *new_image)(const void *bytes, ULONG n, ULONG access); /* 一个新文件，内容是这些，按 access 打开 */
    const char *(WINAPI *named_objects)(void); /* 这个会话放命名对象的目录（\Sessions\<n>\BaseNamedObjects） */
    HANDLE (WINAPI *named_section)(const char *name); /* 在那个目录里建一个有名字的 section（4 KB，能读能写） */
    HANDLE (WINAPI *named_event)(const char *name); /* 在那个目录里建一个有名字的事件 */
    /* 这个进程：PEB 在哪、进程号、GetProcessAffinityMask 给的处理器掩码、优先级类别对应的基本优先级 */
    void (WINAPI *process_facts)(ULONG_PTR facts[4]);
    /* GetSystemInfo 的页大小、最低和最高地址、处理器掩码、处理器个数、分配粒度，GlobalMemoryStatusEx 的物理内存有几页，
     * GetSystemTimeAdjustment 的时钟中断间隔（100 纳秒为单位） */
    void (WINAPI *system_facts)(ULONG_PTR facts[12]);
    LONGLONG (WINAPI *file_time)(void); /* GetSystemTimeAsFileTime */
    void (WINAPI *wait_ms)(ULONG ms); /* 等这么多毫秒 */
    ULONG_PTR (WINAPI *thread_start_address)(void); /* start_thread 开的线程从哪开始跑 */
    void (WINAPI *end_thread)(HANDLE); /* 让 start_thread 开的那条线程返回 3，等它结束 */
    ULONG_PTR (WINAPI *exe_entry)(void); /* 这个进程的 exe 的入口：映像基址加上头里的 AddressOfEntryPoint */
    HANDLE (WINAPI *process_token)(ULONG access); /* 这个进程的令牌，只准这些操作（OpenProcessToken） */
    const char *(WINAPI *test_path)(void); /* 测试文件（set_file 写的那个）的 NT 路径，比如 \??\C:\…\w.txt */
    HANDLE (WINAPI *open_nul)(void); /* NUL 设备，能读能写 */
};
