# ADR 0241：头一回跑别人写的程序：Lua、SQLite 上底座

- 状态：已采用（用户点名插队，接 ADR 0240）
- 日期：2026-12-14
- 靠的是：第一性 2（唯一的标准是真 Windows 的回答）、第一性 3（量过才算）。
  文档「NtQueryFullAttributesFile」「FILE_NETWORK_OPEN_INFORMATION」「FILE_BASIC_INFORMATION」「FILE_RENAME_INFORMATION」
  「ZwSetInformationFile」「Thread Stack Size」「File Attribute Constants」；`man fcntl`（F_GETPATH）、`man rename`（renamex_np、RENAME_EXCL）；
  真 Windows（GitHub 的 Windows Server 2022、2025）答的真程序题和新文件题。Wine 11.0 的 `dlls/msvcrt/file.c`（`_filbuf`）
  只用来找 Lua 一道题和真 Windows 不一样的原因，只当线索。

## 背景

- 以前底座上跑的都是我们自己写的题（整卷、窗口题、三角形）。用户说「能搞一把大的了」，同意从官网下载 Lua 5.5.1 和 SQLite 3.55.0
  的源码（NEEDS_YOU 第 4 项，选的是「Lua 和 SQLite 都下」），编成 Windows 程序，只在底座和测试环境里跑；源码和编出来的程序不进仓库。
- 这是头一回拿别人写的、几万行的真程序来考底座：底座缺什么，由程序自己撞出来。

## 决定

1. **`tools/real-programs/`**：
   - `build.sh <工作文件夹>`：照官网下载页写死的版本和校验值（Lua 两个包 sha256，SQLite SHA3-256）下载、核对，
     对不上就删掉、停下；用 Python 解包（不许路径跑出去），用 mingw（真 Windows 上是 gcc）静态编出 `lua.exe`、`sqlite3.exe`。
   - `run.sh <工作文件夹> [启动程序…]`：一行一题打 `Real/题名<Tab>答案`，只打和机器无关的：Lua 的版本、算术、文件读写改名删除；
     Lua 官方测试**一个文件一题**（29 个加 files.lua，用户模式 `_U`，走完答 ok，没走完记第一个出错的「文件:行」）；
     SQLite 照 `sqlite.sql` 做一遍（建表、插两万行、索引、改、删、完整性、换 WAL 再插、检查点、VACUUM），每行输出一题。
     all.lua 一口气跑全部、一个不对后面的都不跑，所以不用它。
   - `score.sh`：和 `windows/windows-2022.tsv`、`windows-2025.tsv` 比，打「真程序 对了 / 总数」。
   - `answers.yml` 加一步（探路，不算分）：在真 Windows 上下载、核对、编、跑；`ask-windows.sh` 收 `real` 这一段。
2. **栈：最下面 64 KB 以上建线程时就提交**（`base_host::blocks::STACK_GROWS_BELOW`）。Lua 官方测试里递归深的 4 个文件
   （calls、cstack、coroutine、errors）在底座上进程直接退出，Rosetta 说 `unexpectedly need to EmulateForward on a synchronous exception`：
   栈一页一页往下长，碰到保护页的是函数开头连着的几条 push（Rosetta 把它们合成一块翻译），中途缺页它交不出异常。Wine 是整个栈一开始就提交的。
   底座不整个提交：整卷里 4 道启动时的栈题（`start_stack_here`、`_guard`、`_bottom`、`_grow`）照的是真 Windows 一页一页长，整个提交会变错。
   只把最下面 64 KB 以上的一开始就提交：保护页还在 StackLimit 下面一页，从 StackLimit 往下碰还是一页一页长，预留的大小不变，
   4 道都还对；递归再深也只在快用完的最下面 64 KB 里缺页。程序看得到的不同只有 StackLimit 比真 Windows 低、提交的那段大。
   Mac 的匿名内存碰了才真占物理内存，多提交的不花内存。
3. **按名字查全部属性**（`NtQueryFullAttributesFile`）：答 56 个字节的 FILE_NETWORK_OPEN_INFORMATION，时间、属性和 NtQueryAttributesFile 一样，
   分配量、文件尾和第 5 类一样算，后面补 4 个字节的 0（真 Windows 64 位补 0，Wine 不写）。
4. **按句柄查基本信息**（NtQueryInformationFile 第 4 类）：40 个字节，和按名字查的一样算；要读属性的权限，没有答 C0000022。
5. **改名**（NtSetInformationFile 第 10 类）：
   - 先后照别的类（查什么、长度不够 C0000004、放结果的地方、句柄），再要删除的权限（C0000022），名字比给的长 C000000D。
   - 只有一段、不带反斜杠的名字，在原来的文件夹里改（Wine 答 C000003B，是错的）；从头写的照打开文件的规矩找，文件夹没有 C000003A。
   - 目标已经有了：是自己（只改大小写）照改；不替换 C0000035；是文件夹、或者这个进程开着它，C0000022。
   - Mac 上用 `fcntl(F_GETPATH)` 拿到 fd 现在的名字，不替换的用 `renamex_np(RENAME_EXCL)`，替换的用 `rename`；不在一个盘上答 C00000D4。
   - 关上就删的文件（FILE_DELETE_ON_CLOSE）关的时候删它现在叫的名字，中间改过名也删得对。
6. **当前文件夹、程序路径在底座的 C 盘里的写成 `C:\…`**（`base_nt::start::windows_path_in`），和 Wine 一样挑最深的那个盘；别的还是 `Z:\…`。
   以前一律是 Z:，在 C 盘里跑的 Lua 写 `/dev/null` 会碰到 Mac 自己的 `/dev/null`，真 Windows 上没有这个文件。

## 测了什么

- 真 Windows 两版（GitHub 运行 49332289938）：真程序 47 行两版一字不差。Lua 的版本、算术、文件读写改名删除对；官方测试 29 个文件走完，
  files.lua 停在第 467 行（`io.output("/dev/null")`，Windows 上没有这个文件夹）；SQLite 15 行全对，和 Wine k7 一字不差。
  新文件题 23 道两版一样，64 位、32 位都存进 `tools/nt-answers/windows*/`；以前存的答案一行没少。
  中途两次没跑到真程序那一步：一次是「单题」对照时新题只有整卷有（改成只在整卷问的列表里），一次是新题改名、删掉了测试文件，
  放在前面会让后面 `standard_file` 看到新建的文件（NTFS 答的分配量 8 不是 1000），挪到整卷最后。
- 底座（工作文件夹放在底座的 C 盘里，`run.sh` 一遍 3.8 秒）：**真程序 32 / 47**（`score.sh`）：Lua 的 32 行只差 files.lua（停在第 377 行，见下），
  SQLite 15 行一行没对（停在锁文件）。
- 栈：改之前 calls、cstack、coroutine、errors 4 个文件进程直接退出（Rosetta 的那句），改之后各跑 3 次都过；整卷 4 道启动时的栈题照旧对。
- 整卷：老的题 1619 → **1623 / 1684**、按调用 55 → **56 / 61**（NtMapViewOfSection 拿自己这个 exe 当样本的 4 道以前没答，
  要按名字查全部属性），棘轮退出 0，以前对的没有变错。加上新题 **1645 / 1707**、按调用 56 / 62（NtQueryFullAttributesFile 4 / 5，差文件夹那道）；
  只跑新题时 23 道对 22 道。
- 单测：`rename_from` 2 道（三个字段的位置、替换只看第一个字节；名字比给的长、短到连字段都没有）、`windows_path_in` 5 种路径；
  `tests/stack.rs` 改成新的摆法（最下面 64 KB 以上一开始提交，往下碰还是一页一页长）。底座测试两种架构都全过、clippy 两种架构都过。
- 窗口题 208 / 241、三角形 12 / 12、管道 50 / 50，都不变。
- 速度（同一台 Mac）：
  - Lua 官方测试 29 个文件挨个跑，交替 5 轮的中位数：底座 3.62 秒、Wine k7 4.57 秒；差的那 0.9 秒几乎全在 main.lua
    （Wine 真开了 cmd.exe，底座没有 cmd.exe、马上失败，用户模式下这道都算过），别的 28 个两边一样（各 2.6 秒左右，同一套 Rosetta 翻译的代码）。
  - 改之前、改之后的底座交替：空程序启动 24 轮中位 57.0 对 56.6 毫秒；bench 的 10 种调用 10 轮，都在原来的 ±5 纳秒里，没有变慢的。

## 还没解决的（记进困难地图）

- SQLite 停在锁文件（`NtLockFile`）：下一轮出锁的题、问真 Windows，再做 NtLockFile、NtUnlockFile。
- `lua_test_files` 停在 files.lua 第 377 行，和 Wine 一样、和真 Windows 不一样：对只写打开的文件读，Wine 的 msvcrt.dll（底座借的也是它）
  的 `_filbuf` 只回 EOF、不设错误标志，微软的设。不是底座系统调用的事（底座的 NtReadFile 对只写的句柄答 C0000022，和真 Windows 一样）。
- 文件夹的全部属性：真 Windows 答的分配量、文件尾是 NTFS 目录索引的大小（这次是 0xC000），跟着文件夹里有什么变，底座答 0。
- 开着的文件不能被改名盖掉：现在只看这个进程开着的，别的进程开着的还看不到。
