# 0047 `keainie open`：给一个 exe 就能运行

- 日期：2026-12-11
- 状态：已采纳（自主决定；B50a，用户的重点需求「双击 exe 自动运行」的第一步，顾问 1）

## 背景
用户想像在 Windows 上一样双击 exe 就运行。以前要先 `runtime install`、`component install dxmt`、`env create`，
再 `run <环境> <程序>`，还要知道 D3D12 程序要 `--graphics wined3d`。双击的 Mac 应用（B50b）背后需要一个命令把这些都做了。

## 决定
1. **自己写 PE 解析**（`keainie-core/src/pe.rs`）：按微软公开的 PE/COFF 规范和版本资源格式，读架构、窗口还是命令行、
   导入表和延迟导入表、.NET 头、版本信息里的产品名，以及安装包的公开格式标记（Inno Setup 的 rDlPtS 偏移表和说明文字、
   NSIS 数据头、WiX Burn 的 .wixburn 节、InstallShield 的说明文字）。现成的库不读版本资源和安装包标记；自己写不加依赖，
   测试里拼假的 PE 文件，截断到每个长度、改坏每个字节都不 panic。
2. **选环境**：程序就在某个环境的目录里，用那个环境；以前用 open 打开过（环境配置里新加的 `opened_from` 是这个程序），
   用那个环境；都不是的新建一个环境，名字取产品名（没有或不是英文就用文件名），去掉 setup、版本号这类词，重名加 -2。
   **不把新程序放进不是为它建的环境**：比如已经有手动建的 steam 环境时打开下载的 SteamSetup.exe，会新建 steam-2，
   不会往用户的环境里装东西。
3. **图形后端**：新环境里，只导入 D3D12（没有 D3D11、D3D10）的程序用 wined3d（ADR 0042），其他用 auto。已有的环境不改设置，
   不合适时在提醒里给出 `env set` 的命令。
4. **第一次用时自动装**默认运行时和 DXMT（都钉死版本、核对 sha256，和 `runtime install`、`component install` 一样）。
   GStreamer 约 150 MB，不自动装，`doctor` 的 media 项会提示。没装 Rosetta 时停下，让用户本人装。
5. **不打开的程序，说清楚为什么**：DLL、16 位和 DOS 程序、ARM 程序、旁边有 EasyAntiCheat、BattlEye、nProtect GameGuard、
   XIGNCODE3 的游戏（在 exe 的文件夹和往上 3 层找；反作弊不认 Wine，进不了游戏，还可能封号；我们不绕过反作弊，docs/LEGAL.md）。
   现在只接受 .exe，其他类型是 B50c。
6. **`run` 的当前目录改成程序所在的文件夹**（Mac 路径，或者按环境的 dosdevices 找到的 `C:\…` 路径），和 Windows 里双击一样：
   游戏常按相对路径读自己的数据。`notepad` 这类内置程序和相对路径不变。
7. **`--json` 只和 `--dry-run`、`--no-launch` 一起用**：`run` 会等程序结束，中间的输出不是 JSON。MCP 的 open 工具先
   `open --no-launch --json` 准备好环境，再像 run 一样在后台启动。
8. 版本信息里的字符串是从程序文件里读出来的，和程序的输出一样属于不可信的数据（ADR 0044），MCP 的说明里写明；
   环境名只留字母、数字和 -，不会带进别的东西。

## 实测（本机 M2 Max，Keainie Wine k4）
- SteamSetup.exe 认出是 NSIS 安装包、产品名 Steam，计划新建 steam-2；Steam 客户端认出就在 steam 环境里；
  Wine 自带的 notepad、cmd 和探针的架构、子系统、图形接口都对。
- 从 Mac 上的文件夹打开一个测试程序：新建环境、启动、运行完一共 9.6 秒；当前目录是程序的文件夹，按相对路径读文件成功；
  第二次打开用同一个环境。通过 MCP 调 open 结果一样。
- DLL、带 EasyAntiCheat 文件夹的游戏、DOS 程序都拒绝并说明原因。冒烟测试全部通过（run 改了当前目录以后）。

## 后果
- B50b（Keainie.app，双击）、B50c（其他文件类型）、B60（安装后生成 Mac 应用入口）都在这个命令上做。
- 环境配置多一个可选字段 `opened_from`，旧版本 keainie 读新配置时忽略它。
