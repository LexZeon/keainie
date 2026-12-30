# 0404：几个设备、几个进程共用的贴图，内存归底座管，DXMT 用 D3DKMTEscape 和它说话

- 状态：已采用
- 日期：2026-12-30

## 为什么

Direct3D 11 的共享贴图底下是 `D3DKMTCreateAllocation2`、`D3DKMTCreateKeyedMutex2` 那几样系统调用，底座没做，
一种都建不成。光把调用补上还不够：DXMT 原来靠 Metal 的私有方法把贴图和事件变成 mach port，
再登记成全机器都看得见的服务名。私有接口我们不用。

Metal 公开的 `MTLSharedTextureHandle`、`MTLSharedEventHandle` 只能装进 XPC 连接里送，两边得先有一条 XPC 连接。
Windows 的程序是把一个数、一个名字、一个继承来的句柄交给对方，没有这条连接。IOSurface 是公开的，
有公开的办法变成 mach port，任何两个进程之间都能递，Metal 也有公开的方法拿它建贴图。

## 定下的

- **账在底座**：共享的资源、键控互斥、同步对象各占共用表的一项（[0288](0288-named-objects-across-processes.md) 那张表）。老的全局句柄、NT 句柄、名字、权限、
  谁拿着互斥、谁没了算放弃，都由底座照真 Windows 答。
- **内存跟着内核对象活**：建的进程把 IOSurface 交给底座，底座拿着引用。贴图自己放掉了、只剩一个 NT 句柄，内存还在。
  别的进程来要时，底座在进程之间递端口：每个有这种内存的进程登记一个服务 `org.keainie.surface.<进程号>`，
  对得上共用表里那个随机暗号才给。
- **互斥变了只告诉在等的进程**：画面每秒换几十回，照有名字的事件那样叫醒所有底座进程的话，旁边二百条线程的进程每秒白烧 0.4 秒处理器。
  表头另有一个字，只有真有线程在等键控互斥的进程才听；没有别的进程开过的互斥，连这个字也不动。
- **DXMT 和底座说话走 `D3DKMTEscape`**：这是 Windows 上显卡驱动两半之间说私话的公开入口。32 个字节一条，开头是记号，
  一共七句，写在 DXMT 的 `dxmt_shared.hpp` 和底座的 `calls/dxgk.rs`。DXMT 同一份产物还要在别的运行时上跑，
  那里不认这几句，DXMT 就记在自己进程的一张表里：同一个进程照样共享，跨进程答 E_INVALIDARG。
- **互斥配的显卡事件不跨进程**：每个进程一个 `MTLSharedEvent`。自己放的让显卡等，不停 CPU；别的进程放的，
  等底座说那一批画完了再拿到，这一段 CPU 在等。显卡从不等一个可能不会来的信号：放它的进程没了、事件换过了，都算画完。

## 代价和做不到的

- 能跨进程的只有一张、一层、不多重采样、不带深度、不压缩、不是 4:2:2 的二维贴图；别的几种和共享栅栏（`ID3D11Fence`）只在一个进程里共享。
- 跨进程拿互斥比同一个进程贵，要等对方画完。
- 只叫 `Flush`、不用互斥的，两边谁先谁后不保证。真 Windows 的软件画图也不保证（`shorder.cpp` 带 `flush`，一百回错 13 到 100 回）；
  有显卡的真机没问过。
- 底座和 DXMT 要一起换：老的 DXMT 不把内存交给底座，跨进程的开不出来。

题：`tools/nt-answers/` 的 `kmtkey.c`、`shkey.cpp`、`shopen.cpp`、`shproc.cpp`、`shorder.cpp`、`shfence.cpp`、
`shrelay.cpp`、`shmany.cpp`、`shfmt.cpp`、`shself.cpp`、`shgdi.cpp`、`twenty/shtex.cpp`。
真 Windows 的答案都来自没有显卡的 Server 2025，用的是软件画图（WARP）。
