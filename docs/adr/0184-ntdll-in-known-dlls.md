# 0184：底座启动时把 ntdll.dll 放进 `\KnownDlls`：整卷对上 1113 → 1120 道

- 状态：已采用（x86_64 上用带改动的 ntdll.dll 跑整卷，2026-12-13）
- 日期：2026-12-13
- 关联：ADR 0147（名字空间、`\KnownDlls`）、ADR 0183（上一次整卷的状况）

## 背景
整卷里名字空间有 12 道「单题对、整卷不对」。分成两块：

1. 7 道只差 `\KnownDlls\ntdll.dll`：
   - `NtOpenSection/known_dll`、`/known_dll_other_case`、`/known_dll_write`、`/known_dll_query`、`/known_dll_all`；
   - `NtOpenSection/through_a_section`、`NtOpenDirectoryObject/not_a_directory`。

   真 Windows 上程序打得开 `\KnownDlls\ntdll.dll`（第一批名字空间的题，ADR 0147）。
   单题里，测试宿主自己放了一块共享内存冒充它。整卷里底座启动时没放，这几道都答「找不到」（C0000034）。
   测试宿主的注释早就写着「真底座启动时放真的映像，以后再接」。
2. 其余 5 道，连同建 section 5 道、建事件 1 道、等待 1 道：探针经 kernel32 带名字建 section、事件（`Local\名字`）建不成。Wine 的 kernelbase 先按 PEB 里的会话号
   打开 `\Sessions\<会话号>\BaseNamedObjects`，再把 `Local\名字` 相对它建（dlls/kernelbase/sync.c 的
   BaseGetNamedObjectDirectory、get_create_object_attributes，LGPL，只看调用方式）。
   底座给的会话号是 0，名字空间里没有这个目录，也没有 `Local` 这个符号链接。
   这一块要先出题问真 Windows（会话目录、`Local`、`Global` 指到哪），留到下一轮。

这一轮只做第 1 块：真 Windows 怎么答已经有了，不用出新题。

## 决定
1. `Calls::keep_known_image(名字, 文件)`：
   - 从文件建一个映像 section（SEC_IMAGE），和程序 `NtCreateSection` 时给文件句柄一样；
   - 放进 `\KnownDlls`，一直在；
   - 只建，不映射。
2. 程序打开它能要的权限照 ADR 0147：查询和三种映射，要全部权限答 C0000022。
3. `run_in_ntdll` 启动时放 `ntdll.dll`。
   - Wine 的装载器装 dll 时，先按名字找已经装上的，再到 `\KnownDlls` 里找；
   - 找不到、打不开，都接着从文件装（dlls/ntdll/loader.c 的 find_dll_file、open_known_dll）；
   - ntdll.dll 一开始就装上了，所以放进去不改变它装哪个文件。
4. 真 Windows 的 `\KnownDlls` 里还有别的 dll。只放 ntdll.dll：
   - 题只问了它；
   - 放别的 dll 会让 Wine 的装载器改从 section 装它们，那是另一件事。

## 验证
- 新测试 `a_kept_dll_opens_from_known_dlls`（`base/crates/host/tests/api_sets.rs`，借那里编出来的 dll）：
  - 是映像 section；
  - 放的句柄关了还在；
  - 名字不分大小写打得开；
  - 要查询行，要全部权限不行。

  x86_64、arm64 都过。
- 故意改坏 3 处都抓住：放进去什么都不做、放的不是映像、全部权限也给。
  启动时那一行删掉只有整卷看得出来，测试里抓不到。
- 单题照旧 33 / 39。
- `scripts/check-base.sh`：238 通过、0 失败、28 忽略（多的 2 个是新测试在 arm64、x86_64 上各跑一次）。

还修了一处测试：提交前在干净副本里跑检查时，`base/crates/host/tests/run_windows_code.rs` 的
`unmapped_memory_is_gone_and_damaged_files_do_not_leak` 说「放掉以后还能读」。同一个文件里的测试并行跑，这边刚放掉的地址，
别的测试向 macOS 要内存时又拿到了（和 `images.rs` 开头说的是同一回事）。这个文件的 4 个测试改成先拿同一把锁、一个一个跑，
连跑 5 次都过。

## 后果
- **整卷**：答到第 1153 道，**对上的从 1113 道到 1120 道**，对不上的从 40 道到 33 道。
  变的正好是上面 7 道，别的一道没动。
- 名字空间还剩下面这些，都卡在第 2 块：
  - `NtOpenSection/named`、`/named_other_case`、`/is_an_event`、`/root_is_a_section`，`NtOpenDirectoryObject/root_is_a_section`；
  - `NtCreateSection/named_again`、`/named_again_openif`、`/named_again_openif_size`、`/named_like_event`、`/named_like_event_openif`；
  - `NtCreateEvent/named_like_section`、`NtWaitForSingleObject/section`。

## 还没做
- 会话目录和 `Local`、`Global` 这些符号链接（下一轮，先出题）。
- 程序要 MAXIMUM_ALLOWED 时，名字空间现在按「要全部权限」算；系统放的对象给不了全部，就会答 C0000022。没问过真 Windows。
