# 装载、建对象、语言、控件和启动参数

依据为[windows](../../../tools/nt-answers/windows/windows-2025.tsv)、[window](../../../tools/nt-answers/window/windows-2025.tsv)、[notdll](../../../tools/nt-answers/notdll/windows-2025.tsv)、[GetComboBoxInfo](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getcomboboxinfo)。

## 程序怎样问，应该看到什么

NtCreateSection/named_again 撞名答 C0000035，允许打开则 40000000，原长 0x1000。同名事件答 C0000024。NtCreateTimer/win32_named_again 成功、错误 183，坏标志失败 87。NtCreateTimer/bad_type 则为 C00000F2 且不写句柄。装库空文件和缺文件见 notdll 的 empty_0、missing_0。

英文机 NtQueryDefaultLocale 两种选择均 409，坏指针 C0000005。NtQueryInformationProcess/priority_class 成功需 2 字节，长或短都 C0000004，need 保持 99。CreateProcess/ids 各项 1。Window/builtin_ComboBox 查类成功不证明内部编辑框的编号。

| 另外要核的调用 | 成功时看什么 | 反例 |
|---|---|---|
| NtQueryVirtualMemory | shared_page 状态 0x1000 | short_buffer 为 C0000004，unknown_class 为 C0000003。内部专用类无对应卷 |
| NtQueryInformationThread | start_address 需要 8 字节、地址相符 | start_address_short 为 C0000004、所需长度输出为 0，限 64 位卷 |
| 挂起与恢复 | NtSuspendThread/counts 两次挂起返回 0、1，恢复返回 2 | no_access 返回 0xffffffff、错误 5 |
| 创建进程 | inherit_on 与 inherit_off 分别得到 0x2905 与 0x2900 | bad_directory 失败 267 |
| 查询组合框 | [GetComboBoxInfo](https://learn.microsoft.com/en-us/windows/win32/api/winuser/nf-winuser-getcomboboxinfo) 成功非零，返回子控件信息 | 失败为 0，立即记错误。短结构的具体值待答 |

另见[异常](nt-src-exception.md)、[回调](host-src-wine.md)、[语言](host-src-nls.md)、[进程信息](host-src-calls-procinfo.md)。对只在组件间使用的调用，不能用 Win32 失败码猜其参数检查次序。

[CreateFileMappingW](https://learn.microsoft.com/en-us/windows/win32/api/memoryapi/nf-memoryapi-createfilemappingw) 和 [CreateWaitableTimerExW](https://learn.microsoft.com/en-us/windows/win32/api/synchapi/nf-synchapi-createwaitabletimerexw) 重开已有同类对象都返回有效句柄并报 ERROR_ALREADY_EXISTS。两类互相撞名均返回 NULL，错误 ERROR_INVALID_HANDLE。重开映射仍用原大小。[objects.c](../../../tools/nt-answers/clean/objects.c) 每步先设错误 777，分别查初建、重开、两次跨类创建和最后一个句柄关后的结果。

## 验收

现有测试包括 [q_section.h](../../../tools/nt-answers/q_section.h)、[q_timer.h](../../../tools/nt-answers/q_timer.h)、[q_locale.h](../../../tools/nt-answers/q_locale.h)、[q_procinfo.h](../../../tools/nt-answers/q_procinfo.h)、[q_spawn.h](../../../tools/nt-answers/q_spawn.h)、[window.c](../../../tools/nt-answers/window.c)、H/nls.rs。

新增的 [zero.c](../../../tools/nt-answers/clean/zero.c) 查线程创建，[messages.c](../../../tools/nt-answers/clean/messages.c) 查编辑框及短结构，[text.c](../../../tools/nt-answers/clean/text.c) 查装载。child 模式另问优先级透传，不能由查询成功推断设置成功。
