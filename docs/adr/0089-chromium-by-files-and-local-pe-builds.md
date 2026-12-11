# 0089：补丁 0003 按特征文件认 Chromium 程序；本机重编 Windows 侧模块测补丁

- 状态：已采纳（自主决定；B85，通用原则）
- 日期：2026-12-11
- 关联：ADR 0035、0068（补丁 0003）、0084（HoYoPlay 白屏）、B72（k6）、B87

## 背景
Chromium（CEF、Electron）的 GPU 进程往浏览器进程的窗口上画，Mac 驱动做不到，窗口是黑的或白的。
补丁 0003 给 `HKCU\Software\Keainie\InProcessGpu` 里登记的程序加 `--in-process-gpu`。
登记要按程序名一个个来（steamwebhelper、HYP.exe……），Epic、EA、育碧、战网的启动器和各种 Electron 程序都是 Chromium，逐个登记跟不上。
用户要求按通用原则改进。

## 决定
1. 补丁 0003 在程序没登记时按 exe 旁边的文件认：有 `libcef.dll` 或 `chrome_elf.dll`（CEF）、`resources\app.asar`（Electron），
   或者 `resources.pak` 和 `icudtl.dat` 都有（Chromium 都带）。只有其中一半（例如只有 icudtl.dat）不算。
2. 注册表的名单变成例外：值 1 照旧加，值 0 表示「认出来了也不加」，给极少数不认识这个开关的程序用。现有的名单（steamwebhelper、HYP.exe 等）
   照旧写，k4、k5 只认名单。
3. 子进程（命令行有 `--type=`）、已经有这个开关的照旧不加；开关照旧插在程序名后面（ADR 0068）。
4. 运行时能力加 `in_process_gpu_auto`（kernelbase 里有 `resources\app.asar` 这个 UTF-16 字符串就算），`runtime list` 能看到。
5. 和 B87 第一步一起进 k6（B72）。

## 实测（本机，k5 加上重编的 kernelbase，测试环境，`tools/cmdline-probe`）
- k5 原样：登记了的程序开关加在末尾（旧补丁，k6 才带 ADR 0068 的改法），没登记的 CEF、Electron 程序都不加。
- 新补丁：12 项全过（64 位、32 位都是）。登记的程序插在程序名后面；CEF、chrome_elf、app.asar、resources.pak 加 icudtl.dat 四种都认出来；
  只有一半特征、什么都没有的不加；认出来但登记成 0 的不加。
- 速度：每次创建进程多查至多 5 个文件。连续启动 100 个 `cmd /c exit`，k5 原样中位 21.56 秒、新补丁 21.31 秒，差别在误差内。

## 本机重编 Windows 侧模块（`scripts/wine-dev.sh`）
build-wine.sh 的构建目录里，Wine 的构建工具（winebuild、winegcc）是 x86_64 的，这台 Mac 没有 Rosetta，以前每改一次补丁都要等 CI 约一小时。
Windows 侧的代码本来就用 mingw 交叉编译，只是链接要用这两个工具。`scripts/wine-dev.sh` 用 APFS 克隆复制一份构建目录（几秒、几乎不占空间），
从同一份源码编出本机的 winebuild、winegcc 换进去，就能在本机重编 kernelbase、ntoskrnl 这类模块（kernelbase 约 6 秒）。
再用补丁 0001 的 `WINEDLLPATH_PREPEND` 让测试环境先加载新编的 DLL，不用动装好的运行时。
只适合 Windows 侧的补丁；改 Mac 侧（.so）的仍然走 build-wine.sh 或 CI。发布的运行时照旧只由 CI 构建。
