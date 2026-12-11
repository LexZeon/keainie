# 0053 keainie open 和 Keainie.app 打开其他类型的文件

- 日期：2026-12-11
- 状态：已采纳（自主决定；B50c 第一批，用户的重点需求「双击自动运行」）；批处理的运行方式由 ADR 0054 修订

## 背景
B50a、B50b 只认 .exe。下载来的 Windows 软件还常见 .msi 安装包、.bat 启动脚本、环境里的快捷方式 .lnk 和 .chm 帮助；
还有一些类型在 Wine 里根本运行不了（驱动、商店应用包），用户双击了应该得到一句人话，而不是含糊的报错。

## 决定
1. **按扩展名分派，在 `keainie open` 里做**（命令行、MCP、双击三条路一样）：
   | 类型 | 怎么运行 | 当前目录 |
   |---|---|---|
   | .exe（.com 也按 exe 看，大多是 DOS 程序，会说明原因） | 直接运行 | 程序所在的文件夹 |
   | .msi | `msiexec /i <Windows 路径>` | 文件所在的文件夹 |
   | .msp | `msiexec /p <Windows 路径>`；只在装了原程序的环境里（在环境里，或者以前打开过），否则报错说明 | 同上 |
   | .bat .cmd | ~~`cmd /c <Windows 路径>`~~ 直接交给 Wine 运行（ADR 0054） | 同上 |
   | .chm | `hh <Windows 路径>` | 同上 |
   | .lnk | 运行它指向的程序，参数按 Windows 的规则拆开，当前目录用它的工作目录（不存在时用程序所在的文件夹）| |
   Mac 路径换成 Windows 路径按环境的 `dosdevices` 找最长的盘符（`keainie_core::winpath`）；环境还没建好时按 Wine 默认的 `Z:`。
   不用 Wine 的 `start /unix`（按 Windows 的文件关联打开）：那样选环境前看不到要运行什么，没法先检查反作弊、架构，也没法给出说明。
2. **快捷方式只认环境里的**：.lnk 里是 `C:\…` 这样的路径，不在环境里的快捷方式不知道是哪个环境的 C 盘，报错说明。
   指向的程序同样经过 exe 的检查（反作弊、DLL、ARM、16 位）；指向的不是程序（比如另一个快捷方式、文档）时报错。
   解析按微软公开的 [MS-SHLLINK] 规范净室实现（`keainie_core::lnk`），只读文件头、LinkInfo 的本地路径和 StringData，
   每次读都查边界，单元测试把文件截断到每个长度、改坏每个字节都不会 panic。
3. **不能运行的说明原因**：.scr（屏幕保护程序，其实是 exe，常被用来伪装病毒，不直接打开，告诉用户确定可靠时怎么手动运行）、
   .dll .ocx、.sys .drv .inf（驱动）、.cpl、.appx .msix（商店应用包）。.reg、.iso、压缩包先说明还不支持、怎么手动处理，下一批做
   （.reg 要先给用户看改了什么再确认）。
4. **MCP 的 open 工具改成用 `keainie open` 启动**（以前是 `keainie run 环境 程序`，.msi 这些不适用）：先 `--no-launch --json` 准备好，
   再在后台运行 `keainie open <路径>`，这时环境已经有了，直接启动。`--no-launch` 的提示也改成再运行一次 `keainie open`。
5. **Keainie.app 声明这些类型**：系统没有给它们定义 UTI（都是 `dyn.*`），按扩展名声明。.msi .msp .bat .cmd .lnk 的 `LSHandlerRank` 用 Default
   （Mac 上一般没有别的程序打开它们）；.chm 用 Alternate（用户可能装了 Mac 上的 CHM 阅读器，不抢默认）。

## 实测（M2 Max，macOS 27.2.1，k5）
- 用户 steam 环境桌面上的 Steam.lnk（Wine 自己建的）：`--dry-run` 读出目标 `C:\Program Files (x86)\Steam\steam.exe` 和工作目录，
  环境是 steam（只做了 dry-run，没有启动 Steam）。复制到环境外面：报错说明。
- 路径带空格的 `My Tools/Batch Test.bat`：新建环境运行，当前目录是脚本所在的文件夹，相对路径读文件正常。
- wine-mono 自带的 `winemono-support.msi` 复制成 `Down loads/Mono Support.msi`：msiexec 装好，注册表里的安装来源就是这个文件。
- 在测试环境里放一个按 Wine 的格式写的快捷方式（指向 `C:\Tools\Cwd Test.exe`，工作目录 `C:\Tools`）：启动后当前目录是 `C:\Tools`。
- 重装 Keainie.app 后 .msi .bat .lnk .chm 的默认打开程序是 Keainie；`open`（等于在访达里双击）批处理：用已有的环境运行。
- 真的 `keainie mcp` 调 open 工具打开批处理：`exited`，退出码 0，`kind` 是 batch。
- .scr .reg .iso .msix：各自的说明。

## 后果
- 双击自动运行覆盖了常见的文件类型。B50c 剩下 .reg（先给人看再确认）、.iso（hdiutil 挂载找 setup）、压缩包（解压找 exe）。
