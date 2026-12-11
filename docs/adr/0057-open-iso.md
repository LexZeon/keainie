# 0057 打开光盘映像：挂载，运行光盘的安装程序

- 日期：2026-12-11
- 状态：已采纳（自主决定；B50c 第二批，用户的重点需求「双击自动运行」，ADR 0045）

## 背景
老游戏、一些软件是光盘映像（.iso）。以前 `keainie open` 遇到 .iso 只说「先在访达里挂载，再打开里面的 setup.exe」。

## 实测（M2 Max，macOS 27.2.1，k5）
用 mingw 编了一个测试程序当作光盘里的 SETUP.EXE，加上 `autorun.inf`（`open=SETUP.EXE /auto`），用 `hdiutil makehybrid` 做成 ISO：
- 挂载后 Wine 的 mountmgr 自己把它接成 D: 盘：`GetDriveType` 是 5（光驱），卷标和光盘一样，文件系统 CDFS。
  从 `/Volumes/GAMEDISC/SETUP.EXE` 启动，程序看到的自己是 `D:\SETUP.EXE`，当前目录 `D:\`，相对路径能读到光盘上的文件。
- 换盘：环境里的程序开着时在访达里推出第一张（Wine 不挡），挂上第二张，第二张接到同一个 D: 上。
- 同一个映像 `hdiutil attach` 两次拿到同一个挂载点；`diskutil image attach` 不查，会再挂一份（Wine 里多一个盘）。
- `hdiutil attach -readonly`、`hdiutil detach` 在 macOS 27 上提示已弃用；`hdiutil info` 没有提示。

## 决定
1. `keainie open x.iso`：
   - 先用 `hdiutil info -plist` 查这个映像是不是已经挂着（比如在访达里双击过），挂着就用；没有再用 `diskutil image attach --readOnly`（macOS 13 起有）。
     plist 用系统的 `plutil` 转成 JSON 读，不加依赖。
   - 找程序：`autorun.inf` 的 `open=`（`[autorun.amd64]` 优先，和 64 位 Windows 一样；指向 exe 的 `shellexecute=` 也算），
     路径相对光盘根目录，文件名不分大小写；没加引号的带空格的路径从短到长试。`..`、盘符、绝对路径、指到光盘外的符号链接都不认。
     没有或者指错了，找根目录的 setup.exe、install.exe、autorun.exe。都没有就说明已经挂载在哪里，让用户自己打开。
   - 找到的程序和 exe 一样检查（反作弊、DLL、架构……），带 autorun.inf 里的参数，在光盘根目录运行（和 Windows 的自动播放一样）。
   - 盘符交给 Wine 的 mountmgr，不自己建 `dosdevices/d:`。
   - 新环境的名字用映像的文件名，不用安装程序的产品名（光盘上的安装程序常叫 InstallShield、Setup Launcher）。
     环境记下映像的路径（`opened_from`），再打开同一个映像用同一个环境。
   - 光盘一直挂着：安装程序可能还要用，有的游戏运行时也要盘。提示用户装完在访达里推出，换盘时在访达里推出、双击下一张。
   - `--dry-run` 也会挂载：不挂载看不到光盘上有什么。挂载是只读的，和在访达里双击一样。
     （ADR 0058 补充：预览和 `--no-launch` 结束时把这次挂上的推出。）
2. Keainie.app 用系统的 `public.iso-image` 声明 .iso，排在 Alternate：访达双击还是系统自己挂载（多张盘的游戏换盘要这样），
   「打开方式」里选 Keainie 才挂载并运行安装程序。
3. `.img` 格式不一定（CloneCD 之类 macOS 挂不上），还是说明原因，让用户先在访达里试着挂载。

## 实测（实现后）
- 映像没挂载时 `keainie open`：挂载、新建环境 game-disc、运行 `D:\SETUP.EXE /auto`，当前目录 `D:\`；再打开用同一个环境，没有再挂一份。
- 没有 autorun.inf 的盘找到根目录的 SETUP.EXE；空盘说明挂载在哪；不是映像的文件说挂载不了。
- 通过 Keainie.app 打开（`open -a`）：同样运行；系统默认打开 .iso 的还是 DiskImageMounter。
- 单元测试：autorun.inf 的节、大小写、注释、UTF-16、64 位优先；路径解析（带空格、引号、跑出光盘、符号链接）；plist 里找挂载点。

## 后果
- 光盘检查（「请插入光盘」）用的是 Wine 的光驱，大多能过；用了光盘加密（SecuROM、SafeDisc、StarForce）的老游戏要驱动，不支持，这类不绕过。
- B50c 剩下 .reg（先给人看再导入）和压缩包。
