# 0177：底座答文件读写到哪了（NtQueryInformationFile、NtSetInformationFile 的第 14 类）：单题 26 / 32 → 28 / 34，整卷对上 903 → 978 道

- 状态：已采用（x86_64 上经钉死的 k6 ntdll.dll 的入口全对，2026-12-13）
- 日期：2026-12-13
- 关联：ADR 0172（读文件）、0173（开管道）、0176（整卷停在建子进程以前的状况）

## 背景
ADR 0176 以后，整卷里对不上的 111 道有 56 道是读写文件，大半是「读写完当前位置在哪」答成了 -1 或 0。
探针从旁边看位置用的是 kernel32 的 `SetFilePointerEx`（挪 0 个字节，从当前位置算）。Wine 的 kernelbase（LGPL）里它分两步：
1. `NtQueryInformationFile` 查第 14 类 FilePositionInformation；
2. `NtSetInformationFile` 把同一个位置设回去。

这两个调用底座都还没做，所以位置怎么也对不上。

依据的公开文档：
- 「NtQueryInformationFile function (ntifs.h)」「NtSetInformationFile function (ntifs.h)」：第 14 类是当前位置。
- 「FILE_POSITION_INFORMATION structure (wdm.h)」：一个 LARGE_INTEGER。
- 「FILE_INFORMATION_CLASS enumeration (wdm.h)」：最后一个是 FileMaximumInformation，前面一共 83 个。

文档还说，要有读或写数据的权限、要同步打开，但没说做不到时答什么，长度不对、几处都错时先说哪个也没写。这些都出题问。

## 量出来的（第二十六批 38 道，运行 49115083020）
`tools/nt-answers/q_position.h`，查、设各 19 道，用的是新的两种调用名。

64 位在 Server 2022 和 2025 上答得一字不差。32 位只有一处不同：「查什么」不对时答 C0000002，这是 32 位转接那一层的答法，底座不跑 32 位。

- **先后**：
  1. 「查什么」不对 C0000003：是 0，或是 FileMaximumInformation 及以上；句柄不对、长度不够时也先说它。
  2. 长度不到 8 字节 C0000004：句柄不对时也先说它。
  3. 放结果或拿值的地方、IO_STATUS_BLOCK 是空的：C0000005。
  4. 最后看句柄：不存在 C0000008，是事件 C0000024。

  出错时 IO_STATUS_BLOCK 都不动。
- **查**：成功时 Information 是 8，只写 8 个字节；给 16 字节时，后 8 个不动。
- **设**：成功时 Information 是 0。
  - 设到文件末尾以后也行，文件不变长；
  - 最大可以设到 0x7fffffffffffffff；
  - 负数答 C000000D，位置不动；
  - 设完从那里接着读。
- **和文档说的不一样**：
  - 只给了读属性权限（FILE_READ_ATTRIBUTES）的句柄，查和设都成功。
  - 异步打开的也成功：查到 0，因为带位置读不动它；设了以后从旁边看是设的值。
  - 管道查到 0，设也成功。

## 决定
1. `base_nt::file::{query_position, set_position}`：两个调用共用一段先后（`information_file`），每一步都照上面的答案排。
   - 1～83 里除了第 14 类，别的类先答「还没做」（C0000002）。
   - 设了 `KEAINIE_BASE_VERBOSE` 时，底座说一句「还没做第几类」。整卷里已经看到第 4 类（FileBasicInformation）。
2. 位置照旧由放字节的那一层记。`Storage` 多了一个 `position()`：Mac 上是 `lseek(SEEK_CUR)`，管道、终端问不了就答 0。
   不另记一份，理由同 ADR 0172：从终端的 `>` 接过来的文件，位置是和别的程序共用的。
3. 权限照真 Windows 不看。
4. 测试这一侧「从旁边看位置」（`file_position`）以前直接 `lseek`。现在照 kernel32 那样先查、再设回去，有一步不行就是 -1，
   和真 Windows 上看到的走同一条路。
5. 题目在 Mac 上编译用的 `windows.h` 替身补上 `FILE_READ_ATTRIBUTES`（0x80，文档「File Access Rights Constants」）。

## 验证
- x86_64 上经钉死的 k6 ntdll.dll 的入口：20 种调用单题全对，**单题 26 / 32 → 28 / 34**。
- arm64 预览 16 个测试都过，新的 38 道都对上。
- `scripts/check-base.sh`：234 通过、0 失败、28 忽略。
- 故意改坏 11 处都抓住：
  - 先查长度再查类；
  - 第 0 类不算不对；
  - 长度只在句柄是 0 时查；
  - 不查 IO_STATUS_BLOCK；
  - 查时不查放结果的地方；
  - 负数也设；
  - 不是文件答句柄不对；
  - 查完 Information 写 0；
  - 设完 Information 写 8；
  - 位置总答 0；
  - 设了不动。

## 后果
- **整卷**：答到第 1052 道（新题让总数多了 38 道），**对上的从 903 道到 978 道**。
  读文件对不上的从 29 道降到 2 道，写文件从 27 道降到 17 道。还是停在建子进程（`NtCreateUserProcess`）。
- 读写文件还剩 19 道：
  - 事件触发没有，4 道：从旁边看用的是 `WaitForSingleObject`，底座还没做 `NtWaitForSingleObject`；
  - 管道里写进去的读不出来，4 道；
  - 控制台句柄不认，11 道。

## 还没做
- 别的类：第 4 类（FileBasicInformation，整卷里碰到了）、第 5 类（FileStandardInformation，`SetFilePointerEx` 从末尾算、`GetFileSize` 要用）等。
- 用 FILE_NO_INTERMEDIATE_BUFFERING 打开时，位置要是扇区大小的整数倍（文档说的）：底座还没有这种打开方式，没问。
