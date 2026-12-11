# 0085：绝区零实测，反作弊驱动加载失败后闪退；提示改成「现在玩不了」，停在这里

- 状态：已采纳（自主决定；B76 收尾）
- 日期：2026-12-11
- 关联：ADR 0082（HoYoKProtect 只提醒）、0084（HoYoPlay 白屏）、docs/LEGAL.md

## 实测（2026-12-11，Keainie 运行时 k4，环境 steam，DXMT）
1. 用 `steam sync` 建的「Zenless Zone Zero」启动器，按正常流程经 Windows 版 Steam 启动。
   Steam 先弹「Grab a controller」提示框，用户点了 OK；HoYoPlay 启动器白屏的问题由 ADR 0084 修好。
2. 用户点 Start Game：`ZenlessZoneZero.exe` 起来，DXMT 正常出画面（用户看到了画面，日志里加载了 winemetal.dll）。
3. 约 6 秒后，游戏目录的 `driverError.log` 记下 `initDriver Failed: Error [4,1114,0]`：HoYoKProtect 的内核驱动在 Wine 里加载失败。
4. 紧接着米哈游的保护模块 `MHYPBase.dll` 崩溃（Player.log 里同一个地址重复几十层），Unity 的崩溃处理器接住，游戏退出，
   HoYoPlay 跟着退出。从启动到退出约 12 秒，还没到登录界面。

## 决定
1. 按和顾问的约定，反作弊报错就停下记录：不重试，不改任何游戏文件、启动参数和注册表，也不做任何绕过。
2. HoYoKProtect 仍然「只提醒」（照样建启动器，HoYoPlay 本身能用），提醒里写明实测结果：反作弊驱动加载失败、闪退、现在玩不了。
   不改成拒绝：启动器能用，以后 Wine 支持了也不用再改一遍分类；用户看到提醒就不会白等。
3. 要不要往下做「让这个驱动在 Wine 里正常加载」（Proton 对米哈游的游戏做过类似的兼容工作，补的是 Wine 的 ntoskrnl 内核接口，
   不是绕过反作弊），要用户本人决定：即使驱动能加载，账号会不会被当成异常、封不封号都没人能保证。记成 BACKLOG B87，用户点头前不做。
