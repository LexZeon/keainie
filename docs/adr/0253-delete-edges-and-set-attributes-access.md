# ADR 0253：删除的边界（第五十三批），借来的 SetFileAttributesW 要写属性的权限

- 日期：2026-12-14
- 状态：已采纳（底座轮，这一组第三轮；开发流程 v4 的第二轮，ADR 0252）

## 背景

- 第五十三批（Codex T-291，`tools/nt-answers/q_dispose2.h`，32 道）上一轮就在 GitHub 的真 Windows 上跑了两次，
  两次、两版、64 和 32 位一字不差（运行 49397910116、49397942225，`take-answers.py --write` 合进来）。底座先只对 3 道。
- ADR 0251 剩下两道 `SetFileAttributesW`：借来的 kernelbase 只要同步权限就去设属性，底座照真 Windows 答 C0000022。

## 真 Windows 怎么答（第五十三批）

- 设了删除以后，第 5 类的链接数少一个（只有一个名字的是 0，/dispose2_doc_set_a 这些的 `18:0:1`）。
- 有 section 或视图的文件：普通删除（第 13 类、第 64 类的 1）答 C0000121，什么都不改；照 POSIX 删（第 64 类的 3）可以（/dispose2_sec、_view、_ex_sec、_posix_sec）。
- 正在删的文件不能改名，谁设的都一样：C0000022（/dispose2_rename_self、_other）。目标正在删：替换答 C0000056，不替换答 C0000035（/dispose2_target_*）。
- 第 64 类：4（查映像 section）单给成功、不删；8（ON_CLOSE）单给成功、什么都不改；9（删 + ON_CLOSE）答 C00000BB（/dispose2_ex_4、_8、_9）。
- A 设 POSIX 删，B 取消、再设普通删除，A 一关名字就没了（/dispose2_cancel_reset）：POSIX 记在设它的打开上。这推翻了 ADR 0249「后来」第 3 条（照 Codex T-290 记在文件上）。
- 硬链接：删除挂在名字上（A 经 x 设删除，经 y 开的 B 看到的待删是 0），4 道（/dispose2_link_*）。底座还不能建硬链接。

## 决定

- `base_nt::file::dispose_from` 认第 64 类的 4、8：返回 `Option`，只给 ON_CLOSE 是 None（什么都不改），和删一起给是 NOT_SUPPORTED。
- `files.rs`：`standard` 正在删的文件链接数减一（文件夹没问过，不动）；`dispose` 普通删除先看 `has_sections`（这个进程的 `MAPPED`、别的底座进程记在共享表里的，
  和截短用的是同一个，ADR 0243、0244）；`rename` 先看源正在删（C0000022），目标正在删且替换答 C0000056；`calls.rs` 按名字找到正在删的目标、不替换时答 C0000035。
- 照 POSIX 删记回打开上：`MacFile::posix`，只有这个打开自己设的时候改；关的时候文件正在删、它设过 POSIX 就马上删。
  名字删了以后别的打开还看得到正在删、链接数 0（/dispose2_cancel_reset 的 afterA），表里记 `gone`：最后一个关的时候不再按路径删一次
  （那时同名的可能已经是新建的文件了，测试里建一个同名的、关完还在）。
- 借来的 kernelbase：`base/wine-patches/0003`，`SetFileAttributesW` 先要 FILE_WRITE_ATTRIBUTES | SYNCHRONIZE，被拒再照原来只要同步。
  不能只改成要写属性：wineserver 把 FILE_WRITE_ATTRIBUTES 算写，用写打开 Unix 文件，只读的文件会被拒（`server/fd.c` 的 FILE_UNIX_WRITE_ACCESS），
  清只读就不行了——这大概就是 Wine 只要同步的原因。在 Wine 上结果和以前一样。记分牌算「再加改答案的 Wine 补丁」那一栏（ADR 0193）。
  运行时副本 `rt-0013` = `rt-0012` + 这个 kernelbase（`scripts/wine-dev.sh build` 本机 8 秒，strip 后换进去）。

## 结果

- 第五十三批 32 道对 28 道，剩的 4 道都是硬链接；ADR 0251 剩的两道 `SetFileAttributesW` 也对了。
  整卷 1915 → **1945 / 2009**（只换底座、不带 0003 是 1943）、按调用 60 / 69，棘轮过，没有少对的；
  真程序 46 / 47、窗口题 208 / 241、三角形 12 / 12、管道 20 / 20 不变；底座测试、clippy 两种架构都过。
- 量（和上一轮的程序交替成对 16 轮）：开再关文件 1.005、读 4 个字节 0.999、按名字查属性 1.000，没动（关的时候多读一个打开上的标记）。
- 测试：`deleting_follows_batch_53`（链接数、正在删不能改名、目标正在删、有 section 不能普通删），`posix_belongs_to_the_open_that_set_it`
  （照真 Windows 改了断言，加了名字删了以后别的打开看到的、同名新文件不被再删），`disposition_reads_one_byte_or_the_flags` 加 4、5、8、9、0x20。故意改坏链接数、section、源、目标四处，各被抓住。

## 下一步

- 硬链接：NtSetInformationFile 第 11 类（建链接，`CreateHardLinkW`），删除挂在名字上；/dispose2_link_* 4 道等它。
- `base/wine-patches` 三个补丁等 `patches/wine/` 里别人的改动提交后一起挪过去。
