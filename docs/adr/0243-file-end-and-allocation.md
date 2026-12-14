# ADR 0243：改文件尾和分配量：SQLite 在底座上全对

- 状态：已采用（底座轮，接 ADR 0242）
- 日期：2026-12-14
- 依据：
  - 第一性 2（唯一的标准是真 Windows 的回答）；
  - 文档「NtSetInformationFile」「FILE_END_OF_FILE_INFORMATION」「FILE_ALLOCATION_INFORMATION」「SetEndOfFile」「NTFS overview」（簇 4 KB 时文件最大 16 TB）；
  - `man ftruncate`、`man statfs`；
  - 真 Windows（GitHub 的 Windows Server 2022、2025）的答案，运行 49343239423；
  - Codex T-274（SQLite 3.55.0 的 Windows 那一半用到哪些调用：WAL 的 `-shm` 扩容、检查点截 WAL 都走 SetEndOfFile）。

## 背景

ADR 0242 以后，SQLite 换成 WAL，头一回写就停住了：`SetEndOfFile` 走 NtSetInformationFile 第 20 类（文件尾），底座还没做。

## 先问真 Windows

题在 `tools/nt-answers/q_eof.h`，28 道。两版、64 位和 32 位一字不差。

- **变长、变短都行。**
  - 变长补的部分读出来是 0；
  - 当前位置不动（位置 10 截到 4，位置还是 10）；
  - 一样长、改成 0 也行。
- **给的长度**：
  - 不到 8 个字节答 C0000004；
  - 多了不管。
- **值**：
  - 负的、1 PiB、0x7fff_ffff_ffff_ffff 都答 C000000D。
  - Wine 照建了一个 1 PiB 的稀疏文件。
- **权限**：
  - 要写数据的权限：只读、只追加、只有写属性的都答 C0000022；
  - 文件夹答 C000000D。
- **IO_STATUS_BLOCK**：
  - 失败时一个字都不写；
  - 成功时写 0、Information 0；
  - 给 NULL 答 C0000005。
- **有 section 的文件**：
  - 变短答 C0000243（STATUS_USER_MAPPED_FILE），视图拆了、只剩 section 也一样；
  - 变长可以；
  - section 关了以后能截。
- **第 19 类（分配量）**：
  - 按簇往上取整，取整以后比文件尾小才把文件尾截到那里：要 4 个字节，取整成一块，16 个字节的文件不变；要 0，截成 0。
  - 变大，文件尾不变。
  - 有 section 时截也答 C0000243。
- **Wine k7**：28 道里 18 道不一样。
  - 第 19 类全答「还没做」；
  - 失败时也写 IO_STATUS_BLOCK；
  - 只追加、只写属性的也让改；
  - 1 PiB 照建。

## 决定

1. **规矩放在 `base_nt::file::set_end`**，先后照真 Windows：
   - 类、长度（C0000004）、地址（C0000005）、句柄，还是 `information_file` 那一套；
   - 再看写数据的权限（C0000022）；
   - 再看文件夹（C000000D）；
   - 最后看值：负的、比 16 TB 大的答 C000000D。
   - 16 TB 照「NTFS overview」簇 4 KB 时的上限来：1 PiB 已经知道要答 C000000D，16 TB 以内的没问过。
2. **Mac 上用 `ftruncate`。**
   - APFS 变长不先占盘（稀疏），NTFS 会先占。所以比盘上剩的还多时真 Windows 答什么，补了题在问（`/eof_beyond_free_space`）。
3. **「有 section 就不许截短」只看这个进程。**
   - 文件的 section 用的 `MacSource` 建的时候记进 `files::MAPPED`（设备号、inode → 个数），没了的时候减。
   - section 的句柄、视图都拿着它，最后一个没了才减，正好是「视图拆了、只剩 section 也不行」。
   - 程序自己的 exe、dll 映像也算，真 Windows 也不许截正在跑的映像。
   - 还没问：截的地方在视图以外行不行（`/eof_section_shrink_outside_view`，补了题）。底座现在照「有 section 就不行」。
4. **分配量按这个盘的块大小（`statfs` 的 f_bsize）取整。**
   - 查标准信息时的分配量也是按它算的（st_blocks × 512）。
   - 取整以后比文件尾小才截；变大什么都不做，不像 Windows 那样先占盘。

## 测了什么

- **改文件尾的 28 道**：底座全对。
- **整卷**：1709 / 1775 → 1737 / 1803，按调用 58 / 65（NtSetInformationFile 照旧全对）。棘轮过，以前对的没有变错。
- **真程序**：39 → **46 / 47**。
  - SQLite 14 行全和真 Windows 一字不差：WAL 下写、检查点、换回 DELETE、VACUUM、页数、退出码 0。
  - 剩下的 1 行是 Lua 的 files.lua，Wine 的 msvcrt.dll 的事（ADR 0241）。
- **其他检查**：
  - 底座测试 x86_64、arm64 全过，clippy 两种架构都过；
  - 窗口题 208 / 241、三角形 12 / 12、管道 50 / 50 不变。
- **速度**：ADR 0242 的底座和这一轮的交替各跑 10 轮，量了两次，取中位数。
  - 空程序启动 54.8、54.9 → 54.8、55.2 毫秒；
  - 读 4 个字节 868.5、869.0 → 867.0、865.7 纳秒。
  - 这一轮加的代码不在这些调用的路上，有的变快、有的变慢：
    - 等已经好了的事件 76.5 → 66.8、66.2，触发事件 71.7 → 64.8、65.2：ADR 0242 慢下去的又回来了，那几种调用的代码两轮都没动过；
    - 看时间 62.8、62.1 → 68.5、66.7，PeekMessage 空队列 70.8、71.0 → 73.3、72.7。
  - ADR 0242 说的「是代码摆放的事」这下坐实了：照实记下，不退回（困难地图「进出底座的固定开销」那一行）。

## 还没解决的

- **补了两道题**，下一次问真 Windows 时带上：
  - 截的地方在视图以外行不行；
  - 变长比盘上剩的多时答什么。
  - `GetDiskFreeSpaceExW` 在底座上还查不了（NtQueryVolumeInformationFile 的大小那几类没做），底座上那道问不出来。
- **别的进程的 section** 还看不到：两个底座进程，一个映射着，另一个照样能截。和 ADR 0242 的「另一个进程锁住的地方读写」一起，用几个进程共用的表做。
- SQLite 下一步要看的不在底座的调用里：两个进程同时开一个库（`-shm` 跨进程共享、锁），等跨进程那一轮。
