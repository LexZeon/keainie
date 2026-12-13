# 0174：程序所在的 Mac 文件夹不在任何盘上时，Wine 不再崩溃，程序也找得到自己（补丁 0012）

- 状态：已采用（补丁写好，在 k7 的副本上换进去测过，随 k8 发布）
- 日期：2026-12-13
- 关联：B111 的前半（后半是盘符用完，ADR 0151）、ADR 0075（新环境没有整盘的 Z:）、ADR 0089（`scripts/wine-dev.sh`）、B107

## 背景
新环境没有整盘的 Z:（ADR 0075）。程序所在的 Mac 文件夹如果不在环境的任何一个盘里，直接 `wine /路径/程序.exe` 一启动就崩溃（退出码 139）。
经 Keainie 启动不受影响，因为它先把文件夹映射成盘符。可别的路子照样会把这种路径交给 Wine：直接调用 Wine、用相对路径启动、
32 位程序、程序自己用 Unix 路径起别的程序。
2026-12-13 在 k7 上复现，换上自己编的、没改过的 `ntdll.so` 也一样，64 位、32 位都是 139。

## 查到的（读 Wine 源码，LGPL，只为看内部接口）
1. **崩溃**：`dlls/ntdll/unix/file.c` 的 `find_drive_nt_root` 在哪个盘都对不上时，返回「成功」，名字却是空的。
   `get_full_path` 只看返回值，把空名字交给了加载程序。
   同一个文件里的 `unix_to_nt_file_name` 碰到这种情况会退回 `\??\unix\…` 的名字，启动时定当前目录走的就是它。
2. **程序找不到自己**：用相对路径（以前就不崩）、或者修了崩溃以后，程序眼里自己的路径是 `unix\Users\…\程序.exe`，开头的 `\\?\` 没了，
   成了相对路径。打不开自己，也复制不了自己（错误 2），当前目录也一样。Windows 那一侧的 ntdll 有两处把 `\??\` 后面一律当成盘符，
   直接截掉开头 4 个字符：
   - 拼程序和 dll 的完整路径（`FullDllName`，`GetModuleFileName` 拿到的就是它）；
   - 设当前目录（`RtlSetCurrentDirectory_U`）。

   32 位进程里，64 位的 ntdll 先把当前目录设成截坏了的 `unix\…`，32 位的 ntdll 拿这个相对路径再设就失败了，
   退回 `C:\windows`（「could not open working directory」）。
3. 真 Windows 的规矩：`GetModuleFileNameW` 的文档写明，返回的路径格式和模块加载时用的一样，可以带 `\\?\` 前缀
   （learn.microsoft.com「GetModuleFileNameW function」）。Wine 自己的 Mac 一侧（`get_dos_path`）也是这么转的：
   后面是盘符才截掉，`UNC\` 换成 `\\`，其他的都写成 `\\?\…`。

## 决定
补丁 `patches/wine/0012-ntdll-paths-outside-every-drive.patch`，3 个文件、7 处：
1. `get_full_path` 改用 `unix_to_nt_file_name`：不在任何盘上时退回 `\??\unix\…`，和定当前目录一样。
2. `alloc_module`：带盘符的照旧截成 `C:\…`，`\??\UNC\` 照旧换成 `\\`，**其他的保留成 `\\?\…`**。
   `find_fullname_module` 跟着改：比的时候去掉 `\\?\` 再比，用完整路径再加载一次自己还认得出是同一个模块。
3. `RtlSetCurrentDirectory_U`：同样，不带盘符的保留 `\\?\`。原来往当前目录里复制时不查长度，这一支先查：放不下就答
   STATUS_NAME_TOO_LONG，不往外写。带盘符的老路一个字没动。

改的是 Wine 的通用路径规矩，不认程序。按一类修：凡是不在盘上的 Unix 路径都走这条路。

## 验证（`scripts/wine-dev.sh` 的开发目录，换进 k7 的副本；开发目录里底座的补丁先退掉，测完再打回去）
- 小程序（`self.exe`、`self32.exe`，放在不在任何盘上的 `target/b111-probe/`，用绝对路径启动）：

  | | k7 | 改后 |
  |---|---|---|
  | 64 位、绝对路径 | 崩溃（139） | 跑完（0） |
  | 32 位、绝对路径 | 崩溃（139） | 跑完（0） |
  | 32 位、相对路径 | 启动不了（`ShellExecuteEx failed`） | 跑完（0） |
  | 64 位、相对路径 | 启动了，但自己的路径是 `unix\…`，打不开、复制不了自己 | 全对 |

  「全对」是 64 位、32 位都这样：
  - 自己的路径是 `\\?\unix\Users\…\self.exe`，当前目录是 `\\?\unix\…`；
  - 打开、复制自己都成；用完整路径 `LoadLibrary` 自己，拿到的就是自己；
  - 切到自己所在的文件夹以后，用相对名字、完整路径都读到了旁边的文件。
- cmdline 探针（`tools/cmdline-probe`，ADR 0089）64 位从盘外启动：12 项全对，`RESULT ok`。
- **在盘上的老路没变**：同一个小程序放在 x: 盘，64 位、32 位改前改后的输出一字不差。
- Wine 自带的测试，改前改后失败数一样：
  - 64 位从 y: 盘跑：ntdll `path` 4 个失败（989 项）、`env` 0 个、kernel32 `path` 0 个（202588 项）、`module` 1 个；
  - 32 位复制到 x: 盘跑：ntdll `path` 4 个、`env` 0 个、kernel32 `path` 0 个、`module` 0 个。

  64 位 `module` 有一次只跑了 851 项，改前改后再各跑两次都是 856 项，是那一次碰巧少跑了。
  这些失败在 k7 上本来就有，和这次的改动无关。
- 32 位测试放在盘外时，k7 连测试程序都启动不了；改后能跑完。kernel32 `path` 有 13 个失败，都是测试假定当前目录带盘符
  （「expected buf[1] == ':'」），另外 `GetShortPathName` 对 `\\?\unix\` 路径给不出短名字，这是已知的限制。
- 补丁在 k7 的源码（`wine-cx/src`）上打得上，打完和测过的三个文件逐字一样；底座的补丁（`base/wine-patches/0001`，也改 `loader.c`）接着也打得上。

## 后果
- 随 k8 发布；k8 之前装着的 k7 照旧（经 Keainie 启动本来就不受影响）。
- 程序在 `\\?\unix\` 路径下能跑、能找到自己旁边的文件，但要盘符的东西照样不行：短名字，还有把路径第二个字符当冒号的程序。
  所以 Keainie 照旧先映射盘符（ADR 0075、0151），这个补丁管的是绕过 Keainie 的那些路。
- 顺带看到的，和这次无关：32 位的 cmdline 探针直接用 `wine` 启动时（在盘上也一样，k7 也一样）说收到了参数，
  多半是经 `start.exe /exec` 转一道时多带了东西，记到 B107（32 位经 `start.exe /exec` 的问题）。
- 底座那个补丁以后挪进 `patches/wine/` 时编号顺延成 0013。
