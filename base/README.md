# 底座

自己从零写的 Windows 底座。试验版已经发布，在 Keainie 里可以选，不是默认（`keainie runtime install keainie-base-0.1.0`）。

- 许可证：LGPL-2.1-or-later（[COPYING.LIB](COPYING.LIB)），和仓库其余部分（MIT）分开。原因见 [ADR 0119](../docs/adr/0119-own-base.md)。
  `d3d12/`（自己写的 D3D12 → Metal）的文件头标着 MIT，已经随 Keainie.app 发，图形后端叫 `keainie-d3d12`（[ADR 0315](../docs/adr/0315-own-d3d12-in-the-launcher.md)）。
- 现在做到哪、下一步做什么：[攻坚手册](../docs/base-handbook.md)。
- 规矩：Windows 的行为要有微软公开文档或真 Windows 的实测当依据，写在代码旁边；没做的功能明说「还没做」，不悄悄当成成功。
- 检查：`scripts/check-base.sh`。

| 部分 | 做什么 |
|---|---|
| `crates/pe` | 读 exe、dll，摆成装进内存以后的样子，改好重定位，查导出的函数 |
| `crates/nt` | 系统调用的行为里和处理器、Mac 无关的部分：编号表、句柄表、`NtClose`、`NtWriteFile`、`NtTerminateProcess`，程序的内存（申请、释放、改保护、查询），共享内存和文件映射，映射 exe 和 dll（摆好一份、第一次要用时定地址），程序启动时拿到的东西（命令行、环境变量、标准输入输出） |
| `crates/host` | 在 Mac 这一侧把映像经内存表放进内存、接好导入的函数，进程、线程的数据块和启动参数也从内存表要，保护页碰一次就去掉，线程的栈也从内存表要，Windows 代码在这个栈上跑（arm64 也能用），执行（只有 x86_64，经 Rosetta）；程序要开线程时开一条 Mac 线程，结束时还回数据块和栈（ADR 0194）；真的申请、共享、映射内存，第一次写的时候才复制，真的往文件、管道、终端里写，安全地碰程序给的地址；留出低地址、放共享数据页、接系统调用的入口；启动程序 `keainie-base <ntdll.dll> <程序.exe>` |
| `wine-patches` | 借来的 Wine dll 要在底座上跑、要照真 Windows 答，Wine 这边得改的地方（接在 `patches/wine` 后面打，`KEAINIE_BASE=1 scripts/build-wine.sh` 从干净的源码一次编全；默认运行时不带）：打开 dll 时多要执行权限（ADR 0164），新线程清栈前先从上往下碰一遍每一页（ADR 0166）；程序自己抛的异常带标志 0x80、叫「继续」处理函数（`0002`，ADR 0193，对 Wine 本身也是修正）；设属性时多要写属性的权限（`0003`）；读清单的大小用真 Windows 答的第 5 类（`0004`）；格式化数字一个字都没写出来时写 `0`（`0005`）；opengl32 的 unix 那一半装不上也照样载入（`0006`，wined3d、d3dcompiler_47 跟着能用）；应用容器（`0011`，kernelbase、userenv、advapi32），窗口的玻璃告诉底座（`0012`，dwmapi），程序自己写崩溃转储不再是空的（`0013`，dbghelp）；问、设进程的减灾交给底座答（`0009`，kernelbase）；登记项看 32 位还是 64 位那边由底座定（`0016`，kernelbase）；32 位程序换参数照真 Windows（`0017`，wow64）；快捷方式（`0018`，shell32）；安装包给所有人装、修复、半路取消照单子还原（`0019`，msi）；HKEY_CLASSES_ROOT 是用户和机器合并的视图（`0020`，kernelbase、combase、ole32）；彩色表情和图标字体的回退（`0021`，dwrite）；报真的显卡名（`0022`，wined3d）；不让别人截的窗口、调色板（`0024`，user32、gdi32）；没给的参数清零（`0026`，kernelbase）；打开进程带对象属性（`0027`，ntdll）；线程退出放下 OpenGL 上下文（`0029`，opengl32）；提权交给底座（`0030`，ntdll、shell32）；自带控件自己的字节程序读写不到（`0031`，user32）；跨卷挪只读文件照文档算成功，删开着的文件名字当场放（`0032`，kernelbase）；拿令牌开子进程的两种叫法底座分得清（`0033`，advapi32）；整个名字是 CON、COM1 这些才算设备（`0041`，ntdll）；32 位程序照文件夹句柄改成一个字的名字（`0049`，wow64）；换纤程时把栈的两头、当前纤程也抄一份到 gs（`0050`，kernelbase）；触控、笔那一族和几个少有人写的函数（`0051`，user32）；程序在显卡上的优先级（`0052`，gdi32）；A 版和 W 版的过程之间换字照真 Windows（`0034`，user32，一格一格的表在 `tools/nt-answers/ansimap/README.md`）；从右往左的连字上放附加符号不崩（`0035`，gdi32）；公共控件套自带的控件不看它是哪一版（`0036`，comctl32、comctl32_v6）；公共控件的子类，别的线程也问得了、摘得掉（`0047`，comctl32）；Chromium 一类只在显卡库画不进别的进程的窗口时才加 `--in-process-gpu`（`0056`，kernelbase）；几条线程同时头一回连远程调用的算同一伙，句柄串着用不再一半答不对（`0057`，rpcrt4）；注销、关机、重启交给底座，同时登记重启再换的文件不丢（`0080`，user32、wineboot、kernelbase）。号不连的几份在别的批里。照编号打；ntdll 要先打 `patches/wine/0012`，不然 0014 在 `loader.c` 有一块打不上 |
