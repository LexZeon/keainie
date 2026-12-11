# 0092：B87 第二步第一次观察：框架绑定成功，驱动没调任何框架函数，在查内核模块列表后自己报版本检查失败

- 状态：已采纳（自主决定；B87 第二步）
- 日期：2026-12-11
- 关联：ADR 0085（边界）、0087（分步做法、序号命名）、0090（观察办法的五个条件）

## 做法（照 ADR 0090 的五个条件）
- 观察模块 `tools/wdfldr-observe`：真的绑定，交给驱动一张完整的函数表；每一项被调到时记下序号、前六个参数、返回地址，
  然后返回 STATUS_NOT_IMPLEMENTED。不返回成功，不伪造结果。只有 64 位记录。用 `scripts/wine-dev.sh` 建的开发树编译，
  配合 `WINEDLLPATH_PREPEND` 用，同时带上补丁 0007 的 ntoskrnl。
- 单独的测试环境 b87probe（k5，wined3d），不是用户的 Steam 环境。驱动文件原样复制一份进去（sha256 和游戏目录里的一致），不改。
- `sc create <名字> type= kernel binpath= <驱动>`，再 `sc start`。Wine 的 relay（只看驱动线程）和 `+seh` 记录驱动调了哪些接口。
- 驱动文件和日志都留在本机，不进仓库、不上传。下面只写接口名、调用次数和顺序。

## 看到的
1. 驱动能加载了：WDFLDR.SYS 由观察模块提供，原来的 1114 没有了。上游也没有的 7 个函数，加载器照样放行，这次一个都没被调到。
2. 驱动调 WdfVersionBind：组件 KmdfLibrary，版本 1.9，函数表 396 项。绑定成功。
3. 之后驱动**一个框架函数都没调**，只调了 ntoskrnl 的这些接口（共 61 次）：ExAllocatePoolWithTag / ExFreePoolWithTag 各 6 次，
   KeQueryTimeIncrement 5 次，读 KUSER_SHARED_DATA 里的 TickCount（7 次，KeQueryTickCount 的公开写法）和 SystemTime（2 次），
   在自己的服务键下写值（ZwOpenKey、ZwSetValueKey、ZwFlushKey、ZwClose 各 5 次，RtlInitUnicodeString 10 次），
   KeInitializeEvent 2 次，ExSystemTimeToLocalTime 2 次，**ZwQuerySystemInformation 查内核模块列表（SystemModuleInformation）2 次**
   （第一次问长度，第二次取到）。读共享数据的访问都由 Wine 的 ntoskrnl 照常模拟，返回成功。
4. 然后驱动调 WdfVersionUnbind，DriverEntry 返回 0xC0000355（STATUS_DS_VERSION_CHECK_FAILURE）。

## 判断
- 框架这一层不是卡点：驱动在用到任何框架函数之前，就自己判定「版本检查失败」。
- 失败前它从 Wine 拿到的系统信息只有两样：时间和内核模块列表。Wine 的模块列表是假的（源码注释写着
  「FIXME: return some fake info for now」）：固定三个名字，基址是编出来的 0x10000000 起、每个 0x200000，和真正加载的 ntoskrnl 对不上。
  上游 Wine 现在还是这样。这是推测，不是确定：驱动拿列表做了什么，黑盒看不到。

## 决定
1. 下一步先评估「能不能照原意实现」一份真实的内核模块列表：在驱动宿主（winedevice）里，列出这个进程里真正加载的
   ntoskrnl.exe、hal.dll 和各个 .sys 驱动，用它们真实的基址和大小。这是真实信息，不是为了让检查通过而编的，对所有查模块列表的驱动和工具都有用，
   能提交给上游。请顾问复核。
2. 如果换成真实列表后驱动还是在没有新的接口调用的情况下报版本检查失败，说明它查的是 Wine 这边看不到的东西（例如内核内部结构），
   就停下：写进 docs/stuck，对用户直说「做不到，绝区零现在玩不了」。不改 Wine 报的 Windows 版本、不伪造模块或内核数据去迎合它。
3. 观察模块不随运行时发布：它只是开发工具，真正发布的 wdfldr.sys 要等函数表里被调到的项都能照文档实现。
