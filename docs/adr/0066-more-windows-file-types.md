# 0066 exe 之外更多的 Windows 文件：.vbs 能运行，其他说明原因

- 日期：2026-12-11
- 状态：已采纳（自主决定；B50g，用户重点「记得不止exe，还要类似的」，顾问提的清单）

## 背景
用户提醒双击不只是 exe。顾问提的清单：Windows 脚本 .vbs .vbe .wsf 用 Wine 的 wscript 运行，.js 不登记；
.msu、ClickOnce（.appref-ms .application）、.hta、.pif 说明原因；.reg 改 Default；README 加一张支持情况表；.rar 要不要改 Default 待定。

## 实测和源码（CrossOver 26.3.0 的 Wine 11，运行时 k5）
- `wscript t.vbs a b`、`wscript t.js`：都能运行（写出了文件，参数个数对）。
- `wscript t.vbe`、`wscript t.wsf`：退出码 1。wscript 按扩展名查 `HKCR\.xxx` → `ScriptEngine` 找脚本引擎，
  Wine 只登记了 `.vbs`（VBSFile）和 `.js`（JSFile）（dlls/scrrun/scrrun.rgs），.vbe .jse .wsf 都没有，也没有解析 .wsf 的代码。
- `mshta t.hta`：日志里是「mshta.exe is a stub!」，programs/mshta/main.c 只打印这一句就退出。
- Wine 里没有 ClickOnce（没有 dfshim、dfsvc）。

## 决定
1. 新的类型 `Kind::Script`：只有 .vbs。`wscript <Windows 路径>`，在脚本所在的文件夹运行；环境选择和「从网上下载」的确认都和 .bat 一样。
2. 只说明原因、不运行：.vbe .jse（加密脚本，wscript 不认）、.wsf（wscript 不支持）、.hta（mshta 是空壳，没有手动运行的办法）、
   .pif（DOS 程序的设置，也常被用来伪装 exe）、.msu（Windows 更新包）、.appref-ms .application（ClickOnce）。
   .js 也不打开：Mac 上它一般是 JavaScript 源码；说明里给出手动用 wscript 运行的命令。
3. Keainie.app 登记：.vbs 加进 Default；.reg 改成 Default（文本编辑器常顺带用 Alternate 登记 .reg，双击时还是 Keainie 先列出会改什么）；
   上面那些只说明原因的，再加上原来就说明原因的 .scr .appx .appxbundle .msix .msixbundle，登记为 Alternate：
   没有别的程序登记时双击就由 Keainie 说明原因，不然系统只说「没有程序能打开」；别的程序登记了就用别的程序。.js 不登记。
4. .rar 保持 Alternate：没装解压软件时双击已经是 Keainie（只有 Alternate 登记时系统也会选它，.reg 原来就是这样）；
   装了 The Unarchiver 这类软件，就该让它打开。改成 Default 会和那些软件抢，结果不确定。
5. README 加一张表：每种文件双击时由谁打开、Keainie 怎么做、为什么不行。
6. 测试 `app_file_types_match_open` 读 Info.plist 和 main.swift：登记了的扩展名要么能打开、要么有说明（不能是「不认识」），
   打不开的只能排 Alternate，能打开的要在「选择程序…」里，.js 不能登记，.reg .vbs 是 Default、.rar .hta 是 Alternate。

## 验证
- 单元测试：各扩展名的分类和说明；.vbs 的启动命令是 `wscript Z:\…`、工作目录是脚本所在的文件夹；上面的登记检查。
- 本机：`keainie open t.vbs` 新建环境并运行，脚本写出了文件；再打开用同一个环境（以前打开过）。
- LaunchServices（`NSWorkspace.urlForApplication`）：.vbs .reg .rar .hta .msu .pif .vbe .wsf .scr .appref-ms .application .msixbundle
  都是 Keainie；.js 是浏览器；.zip 是归档实用工具。
- 用 `open` 模拟双击：.vbs 运行了；.hta 弹出「没法打开「h.hta」」和说明，点「好」后 Keainie 退出。
  .vbs 还在运行时打开 .hta，两个窗口都在，关掉说明后一起收起。第一次手测时没看到 .hta 的提示框，换两种时机重试都没有复现。
