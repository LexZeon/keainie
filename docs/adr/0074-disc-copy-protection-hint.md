# 0074 认出光盘防拷贝时提示「游戏可能启动不了」

- 日期：2026-12-11
- 状态：已采纳（自主决定；BACKLOG B71，顾问审查 b607a42）

## 背景
老游戏的光盘常带 SafeDisc、SecuROM、StarForce、LaserLock、TAGES 这类防拷贝，它们要装 Windows 驱动。
Wine 对这些驱动的支持不完整，游戏装得上，启动时却常常报「找不到光盘」或者直接退出，用户不知道为什么。
LEGAL.md：不碰破解，也不做 DRM、免 CD 的绕过。

## 决定
1. `pe::copy_protection(文件夹, 层数)` 只看文件名认这几种防拷贝，按 SafeDisc、SecuROM、StarForce、LaserLock、TAGES 的顺序返回；
   不分大小写，ISO9660 文件名末尾的版本号 `;1` 去掉再比；最多看 1 万个文件。
2. `keainie open` 打开 .iso 时看光盘根目录和下一层（TAGES 的驱动在 `NT\`、`Sys\` 这类文件夹里）；
   打开 exe 时只看 exe 所在的文件夹（`Inspection.copy_protection`，JSON 里为空时不输出）。
3. 认出来只加一条提示：「光盘上（程序旁边）有 X 防拷贝的标记文件：这类防拷贝要装 Windows 驱动，Wine 对它的支持不完整，
   能装上，但游戏可能启动不了，或者说找不到光盘（Keainie 不做任何绕过）。这个游戏在 Steam、GOG 这类商店有重新发行的版本的话，
   那种版本一般不用光盘」。照样能装、能运行，不拒绝；不提免 CD 补丁、破解这类办法（测试里检查提示不含「免」「破解」「crack」）。
4. 标记文件名只收公开资料里写明的、不像普通文件的名字：

| 防拷贝 | 文件名 | 出处 |
|---|---|---|
| SafeDisc | `*.icd`、`00000001.tmp`、`clcd16.dll`、`clcd32.dll`、`clokspl.exe`、`dplayerx.dll` | [维基百科 SafeDisc](https://en.wikipedia.org/wiki/SafeDisc)（「所有 SafeDisc 加密的光盘都有一个 ICD 文件」，V1 光盘上的文件列表） |
| SafeDisc | `secdrv.sys`、`drvmgt.dll` | 维基百科同上（secdrv.sys 是 SafeDisc 的驱动）；BinaryObjectScanner `Macrovision.SafeDisc.cs` |
| SecuROM | `cms16.dll`、`cms_95.dll`、`cms_nt.dll`、`cms32_95.dll`、`cms32_nt.dll` | BinaryObjectScanner `SecuROM.cs` |
| StarForce | `protect.x86`、`protect.x64`；或者同一个文件夹里 `protect.dll`、`protect.exe`、`protect.msg` 有两个 | BinaryObjectScanner `StarForce.cs`（它也按几个文件的组合认） |
| LaserLock | 文件夹 `LASERLOK`；`laserlok.in`、`laserlok.o10`～`.o12`、`laserlok.out`、`l16dll.dll` | BinaryObjectScanner `LaserLok.cs` |
| TAGES | `atksgt.sys`、`enodpl.sys`、`hwpsgt.sys`、`ithsgt.sys`、`lemsgt.sys`、`lilsgt.sys`、`lirsgt.sys`、`litdpl.sys`、`tandpl.sys` | BinaryObjectScanner `Tages.cs` |

   BinaryObjectScanner：<https://github.com/SabreTools/BinaryObjectScanner>（MIT），`BinaryObjectScanner/Protection/` 下的文件。
   只引用文件名这种事实，不抄它的代码。维基百科的 SecuROM、StarForce、LaserLock、TAGES 页面没有列文件名。
   故意不收的：`NOMOUSE.*`、`protect.dll` 单独一个、TAGES 的 `devx.sys`、`vtpr.sys` 这类太普通或者出处只在注释里的名字；
   新版 SecuROM（7 以后）没有单独的文件，认不出来，这条提示不覆盖它。

## 验证
- `finds_copy_protection_markers`：干净的光盘（含单独一个 `protect.dll`）不提示；`GAME.ICD;1` 认成 SafeDisc；
  `NT/LEMSGT.SYS` 层数 0 看不到、层数 1 看得到；SafeDisc、SecuROM、StarForce、LaserLock 同时出现时按固定顺序；
  exe 旁边有 .ICD 时 `inspect` 认出 SafeDisc，下一层的不看。
- 用 `hdiutil makehybrid` 做两张 .iso（cpu-probe 改名 SETUP.EXE；一张加 `GAME.ICD`、`NT/LEMSGT.SYS`），
  `keainie open --dry-run`：带标记的提示「SafeDisc、TAGES」，干净的没有这条；两张都推出了。
