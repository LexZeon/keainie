# 0164：底座的盘：Z: 是 Mac 的根，C: 是底座自己的文件夹，`C:\windows\system32` 只读地挂运行时的 dll

- 状态：已采用（x86_64 上经钉死的 k6 ntdll.dll 验证，2026-12-13）
- 日期：2026-12-13
- 后来改了：`system32` 不再是只读地挂，见 [ADR 0406](0406-system32-is-a-layer.md)（2026-12-31）
- 关联：ADR 0157（盘符和文件名）、ADR 0158（打开已有的文件）、ADR 0162（第 ② 关走 ntdll.dll 自己的启动流程）

## 背景
ADR 0162 的进展停在：hello.exe 经 `keainie-base --ntdll-start` 跑，ntdll.dll 的初始化走完，说
「could not open working directory」，再说「could not load kernel32.dll, status c0000135」。底座一个盘符都没配：
程序路径、当前文件夹都写成 `Z:\…`（`base_nt::start::windows_path`，和 Wine 一样），Z: 却没对到任何地方。

ntdll.dll 找 kernel32.dll 的顺序（读 Wine 的 `dlls/ntdll/loader.c`，LGPL，只为接口）：程序所在的文件夹、当前文件夹、
`C:\windows\system32`、`C:\windows\system`、`C:\windows`，再是 PATH。和文档「Dynamic-link library search order」一致。

## 决定
`run_in_ntdll` 开始时配好三样（`run::set_drives`）：

1. **Z: 对 Mac 的 `/`**，和程序路径的写法对上。
2. **C: 对底座自己的文件夹**：这台 Mac 的临时文件夹里的 `keainie-base/drive_c`（2026-12-13 起挪到 `~/.keainie/base/drive_c`，ADR 0215「后来」），里面先建好 `windows`。几次运行共用，不碰用户的环境。
   以后到了要给用户用的时候，C: 跟着环境走，那时再定。
3. **`C:\windows\system32` 只读地挂 ntdll.dll 所在的文件夹**（运行时的 `lib/wine/x86_64-windows`）。里面就是 Wine 的 PE dll，
   不需要 Wine 前缀那种占位的假 dll。

「挂」是 `files::Drives` 新加的：盘下面某一处对到另一个 Mac 文件夹（`mount_read_only`）。找文件时先看挂上的里面最深的那个，
不分大小写；挂上的文件夹里要写、追加、写扩展属性、删子项、写属性、删、改权限、改所有者，都回 C0000022。依据：文档
「Windows Resource Protection」，系统文件只有 TrustedInstaller 能改，管理员也不行。这样程序怎么折腾也改不了运行时。

## 结果
- 「could not open working directory」没了。
- ntdll.dll 在 `C:\windows\system32` 找到了 kernel32.dll，然后说「could not load kernel32.dll, status **c0000022**」（拒绝访问）。

原因不在底座：Wine 的 ntdll.dll 打开 dll 时只要 `GENERIC_READ | SYNCHRONIZE`，接着建 `PAGE_EXECUTE_READ` 的映像 section。
真 Windows 不给：`NtCreateSection/image_file_read` 在 2022、2025 上，`PAGE_EXECUTE_READ` 那一格都是 C0000022。
Wine 自己没发现，是因为它的 unix 侧建映像 section 只要求文件有读权限（`dlls/ntdll/unix/sync.c`）。
底座照真 Windows 的规矩不改，不然这道单题就错了，记分牌会降。

## 下一步（试过了）
**改 Wine 这边**：给我们的 Wine 加补丁，ntdll.dll 打开 dll（`open_dll_file`，还有 32 位用的 wow64cpu.dll）时多要 `FILE_EXECUTE`，
和真 Windows 的装载器一样。对 Wine 本身没有影响，它的 server 不看这个权限。

在开发目录里试过（`scripts/wine-dev.sh build <开发目录> ntdll`）：把 k6 的 `x86_64-windows` 复制一份，换进改过的 ntdll.dll，
再用它跑 hello.exe。kernel32.dll 装上了，ntdll.dll 接着调用还没做的 `NtInitializeNlsFiles`、`NtGetNextThread`，最后不出声地以 0x35
（找不到 dll）退出。这是因为 hello.exe 导入的 `api-ms-win-crt-*` 是 API 集合的名字：Wine 的 unix 侧会把 `apisetschema.dll` 的
`.apiset` 段放进内存，填进 PEB 的 `ApiSetMap`（`dlls/ntdll/unix/loader.c` 的 `load_apiset_dll`），底座还没做。

所以接下来是：
1. 补丁进 `patches/wine/0012`。现在那个文件夹里有中文候选窗口那组没提交的改动，等那组提交了再放，免得混在一起；
2. 底座照 Wine 的 unix 侧放 API 集合表；
3. 补 `NtInitializeNlsFiles`、`NtGetNextThread`。

第 ② 关的测试（`through_ntdlls_own_start_it_finds_kernel32_in_system32`，`scripts/check-base.sh` 带上）先钉住现在停的地方：
k6 的 ntdll.dll，退出码 0x22。

## 没选的
- **底座对映像 section 放宽**：和真 Windows 不一样，那道单题会错。
- **只做 `\KnownDlls`**（真 Windows 开机时为常用的系统 dll 建好 section，Wine 的装载器也先找它）：只管得了名单上的系统 dll，
  程序自己带的 dll 照样要从文件建 section，还是会被拒。
- **照 Wine 前缀放占位的假 dll**：还要让 ntdll.dll 认出假 dll、转去找真的，又多一截 unix 侧的接口，没有好处。
- 32 位程序要的 `C:\windows\syswow64` 还没挂，32 位走 ntdll.dll 的启动流程时再做。
