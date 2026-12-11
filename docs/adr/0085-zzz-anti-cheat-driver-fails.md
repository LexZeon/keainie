# 0085：绝区零实测，反作弊驱动加载失败后闪退；提示改成「现在玩不了」，停在这里

- 状态：已采纳（自主决定；B76 收尾）
- 日期：2026-12-11
- 关联：ADR 0082（HoYoKProtect 只提醒）、0084（HoYoPlay 白屏）、docs/LEGAL.md

## 实测（2026-12-11，Keainie 运行时 k4，环境 steam，DXMT）
1. 用 `steam sync` 建的「Zenless Zone Zero」启动器，按正常流程经 Windows 版 Steam 启动。
   Steam 先弹「Grab a controller」提示框，用户点了 OK；HoYoPlay 启动器白屏的问题由 ADR 0084 修好。
2. 用户点 Start Game：`ZenlessZoneZero.exe` 起来，DXMT 正常出画面（用户看到了画面，日志里加载了 winemetal.dll）。
3. 约 6 秒后，游戏目录的 `driverError.log` 记下 `initDriver Failed: Error [4,1114,0]`：HoYoKProtect 的内核驱动在 Wine 里加载失败。
   1114 是 Win32 的 `ERROR_DLL_INIT_FAILED`（初始化例程失败，顾问核对）。
4. 紧接着米哈游的保护模块 `MHYPBase.dll` 崩溃（Player.log 里同一个地址重复几十层），Unity 的崩溃处理器接住，游戏退出，
   HoYoPlay 跟着退出。从启动到退出约 12 秒，还没到登录界面。

## 决定
1. 按和顾问的约定，反作弊报错就停下记录：不重试，不改任何游戏文件、启动参数和注册表，也不做任何绕过。
2. HoYoKProtect 仍然「只提醒」（照样建启动器，HoYoPlay 本身能用），提醒里写明实测结果：反作弊驱动加载失败、闪退、现在玩不了。
   不改成拒绝：启动器能用，以后 Wine 支持了也不用再改一遍分类；用户看到提醒就不会白等。
3. 要不要往下做「让这个驱动在 Wine 里正常加载」（Proton 对米哈游的游戏做过类似的兼容工作，补的是 Wine 的 ntoskrnl 内核接口，
   不是绕过反作弊），要用户本人决定：即使驱动能加载，账号会不会被当成异常、封不封号都没人能保证。记成 BACKLOG B87，用户点头前不做。
4. B87 的边界（和顾问定的，用户点头以后也照这个做）：
   - 只做「照公开文档实现 Windows 内核 API」的通用实现，能提交给上游 Wine 的那种。不为 HoYoKProtect 写任何特判，
     不伪造返回值去骗过检查，不伪装成真 Windows、不隐藏 Wine；只为了让它通过而做的改动都算绕过，不做。
   - 查它要什么只用黑盒方法：读 PE 导入表里的函数名（读数据，不是反汇编）、Wine 的 relay 和 trace 日志、ntoskrnl 打出来的
     FIXME 和 stub。不反汇编、不调试 HoYoKProtect.sys 和 MHYPBase.dll（docs/reverse-engineering-policy.md）。
   - 先查上游：上游 Wine、Proton 的 Wine 里 ntoskrnl 已有的实现（LGPL，署名）优先用。先查清 Proton 能玩靠的是什么：
     上游已有的 API、Proton 的专门补丁，还是米哈游给 Steam Deck 做的适配。如果是最后一种，那是对方服务端或客户端放行的，
     我们复现不了，也不该仿冒。
   - 工作量大、没有把握，账号风险用户自己担；比值如实写，排期等用户决定。
   - 不读、不参考微软用 MIT 许可公开的 WDF 源码（Windows-Driver-Frameworks），也不参考从它衍生的代码（例如 ReactOS 的 WDF）：
     仓库里不放微软的文件，代码要能提交到上游 Wine。以后真要用，先查清 Wine 上游的态度，由用户决定（顾问提出，ADR 0087）。
5. 用户 2026-12-11 回复「按照通用原则做」，B87 开始做，调查结果和分步做法见 ADR 0087。
