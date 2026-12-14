# ADR 0250：查卷的容量（NtQueryVolumeInformationFile 第 3、7 类）

- 日期：2026-12-14
- 状态：已采纳（底座轮，这一组第三轮，接 ADR 0249）

## 背景

- 程序问盘还剩多少地方（`GetDiskFreeSpaceW`、`GetDiskFreeSpaceExW`，装程序前、存档前、下载前常问），Wine 的 kernelbase
  走 `NtQueryVolumeInformationFile` 第 3 类（FileFsSizeInformation）、第 7 类（FileFsFullSizeInformation）。底座只做了第 4 类（设备），
  这两类答 C0000003。
- Codex T-281 出的题（`tools/nt-answers/q_capacity.h`，17 道，ADR 0248 问过真 Windows）：Server 2022、2025，64、32 位四份一字不差。
  题目不比具体数字（两次之间剩的会变），只比写了多少、后面动没动、几个数的关系，和 `GetDiskFreeSpaceW`、`GetDiskFreeSpaceExW` 对不对得上。

## 真 Windows 怎么答

- 第 3 类写 24 个字节（总簇数、能用的簇数、每簇几个扇区、每扇区几个字节），第 7 类写 32 个（总簇数、调用者能用的、真剩的、每簇扇区、每扇区字节）；
  给 40 个字节也只写这么多，Information 就是 0x18、0x20。
- 短一个字节答 C0000004，答案和 IO_STATUS_BLOCK 都不动；句柄关了答 C0000008，关了又短还是先说长度。
- 只有同步权限的句柄、文件夹的句柄都能查。调用者能用的不比总的多，第 7 类里也不比真剩的多；两类的总数、扇区一样；
  和 `GetDiskFreeSpaceW` 的扇区数、字节数一样，`GetDiskFreeSpaceExW` 的总字节数除以簇大小就是总簇数，三个字节数都是簇的整数倍。

## 决定

1. **规矩在 `base_nt::file::query_volume`**：认第 3、4、7 类（8、24、32 个字节），先看类、再看长度、最后看句柄（和第 4 类一样）；
   摆法在 `capacity_answer`（文档「FILE_FS_SIZE_INFORMATION」「FILE_FS_FULL_SIZE_INFORMATION」）。数从 `Storage::capacity` 来，
   管道、控制台还没问过，答还没做。
2. **Mac 那一边**（`MacFile::capacity`）：`fstatfs` 这个文件所在的盘。一个簇就是 Mac 盘上的一块（f_bsize，APFS 是 4096），
   总数 f_blocks，调用者能用的是普通用户能用的 f_bavail，真剩的是 f_bfree（不比总数多，能用的也不比真剩的多）。
   Mac 不说扇区多大（要开盘的设备才问得到，那要权限），块是 512 的倍数时按 512 字节一个扇区（文档「Advanced format (4K) sector hard drives」：
   多数盘对外说 512 字节的逻辑扇区），不是就当一块一个扇区。
3. 交给程序的是 Mac 那个盘的大小和剩的地方，和 Wine 一样；不另外假装一个盘。

## 结果

- 17 道全对，`GetDiskFreeSpaceW`、`GetDiskFreeSpaceExW` 的两道对照也对了。整卷 1858 → 1875 / 1937、按调用 59 / 69，没有少对的，棘轮过；
  `NtQueryVolumeInformationFile` 只剩 `device_console`（控制台，等 T-287 那批）。
  真程序 46 / 47、窗口题 208 / 241、三角形 12 / 12、管道 50 / 50 不变。
- 测试：`tests/capacity.rs` 照题目从调用入口问（文件和文件夹、只有同步权限、给正好和长的、短一个字节、关了的句柄、关了又短），
  簇大小和总数和 `statfs` 对；`file.rs` 的 `capacity_is_laid_out_like_the_documents` 看摆法。故意把第 3 类写成 32 个字节、先看句柄再看长度，都抓住。
- 量（和上一轮交替成对 16 轮，比值中位数）：开再关文件 1.002、读 4 个字节 1.002、等事件 0.993、触发事件 1.012、读注册表 0.993，有快有慢，是噪声；
  这一轮没碰常走的路。

## 下一步

- Codex T-290 审了 ADR 0249，挑出三处要修，排到下一组底座第一轮：
  ①最后一个打开关掉时先清了「正在删」再删，中间按名字找能找到；按名字找时拿到的属性可能是删之前的。
  ②打开时带 FILE_DELETE_ON_CLOSE 的，那个文件对象一关就删了，真 Windows 要等别的打开都关了（`NtCreateFile/share_all_delete_on_close` 的 held 是 C0000056，现在答 C0000034）。
  ③照 POSIX 删的标记记在设的那次打开上，别的打开取消、再设普通删除以后还留着。
- T-289 第五十二批题稿（设基本信息，`q_basic.h`）交了，先问真 Windows，再做第 4 类「设」和建文件时的属性。
