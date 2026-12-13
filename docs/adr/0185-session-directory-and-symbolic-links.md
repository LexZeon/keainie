# 0185：底座有了会话目录和符号链接：单题 33 / 39 → 34 / 40，整卷对上 1120 → 1173 道

- 状态：已采用（x86_64 上用带改动的 ntdll.dll 跑整卷，2026-12-13）
- 日期：2026-12-13
- 关联：ADR 0147（名字空间）、ADR 0184（上一轮，留下这一块）

## 背景
整卷里还有 12 道「单题对、整卷不对」，都是探针经 kernel32 带名字建 section、事件（`Local\名字`）建不成：
- Wine 的 kernelbase 先按 PEB 里的会话号打开 `\Sessions\<会话号>\BaseNamedObjects`，
  再把 `Local\名字` 相对它建（dlls/kernelbase/sync.c 的 BaseGetNamedObjectDirectory、get_create_object_attributes，LGPL，只看调用方式）；
- 底座给的会话号是 0，名字空间里没有这个目录，也没有 `Local` 这个符号链接。

公开文档里有的：
- 「ZwOpenSymbolicLinkObject」「ZwQuerySymbolicLinkObject」：参数、放不下答 STATUS_BUFFER_TOO_SMALL；
- 「Kernel object namespaces」：每个会话有自己的名字空间；`Global\`、`Local\` 前缀分大小写；`Session\` 系统留着用；
  会话 0 只给服务用，第一个登录的用户是会话 1；
- 「PEB structure」：PEB 里有 SessionId。

链接指到哪、名字分不分大小写、经链接建东西、查链接的细节，文档没写，这一轮先出题问。

## 标准答案：第三十一批 40 道
`tools/nt-answers/q_link.h`，整卷、单题共用；单题里归 `NtOpenSymbolicLinkObject` 一组。
- 两次运行：49132718500 问了 35 道，49133214199 补了 6 道（权限给 0 的那道改成两道）。
- 两台机器、64 位和 32 位，四份答案一模一样。
- 答案里不写会话号：链接指到哪只比是不是会话目录本身、`\BaseNamedObjects`、`\Sessions\BNOLINKS`。

真 Windows 怎么答：
1. 会话目录和 `\BaseNamedObjects` 里各有三个链接：
   - `Local` 指自己那个目录；
   - `Global` 指 `\BaseNamedObjects`；
   - `Session` 指 `\Sessions\BNOLINKS`。

   `\Sessions\BNOLINKS` 里按会话号起名的链接，指会话目录。
2. 标准答案机上程序不在会话 0：会话目录里的 `Local` 指的不是 `\BaseNamedObjects`。
3. `\Sessions\0` 这个目录有，`\Sessions\0\BaseNamedObjects` 没有（C0000034，不是上一级找不到的 C000003A）。
4. 打开链接本身：
   - 名字不分大小写，给不给 OBJ_CASE_INSENSITIVE 都一样，和目录一样；
   - 最后一段是链接就打开链接本身（`Local\Global` 打开的是 `Global`）；
   - 一点权限都不要答 C0000022；会话目录本身不是链接，答 C0000024。
5. 打开目录时，最后一段是链接就跟过去：`Local`、`Global`、`Session` 都当目录打得开。
6. 经链接建事件：
   - `Local\名字` 建在会话目录里，`Global\名字` 建在 `\BaseNamedObjects` 里，`Local\Local\名字` 也行；
   - 中间那段的大小写照程序给的比：`local\名字` 不给 OBJ_CASE_INSENSITIVE 答 C000003A；
   - 建一个和链接同名的事件，给不给 OBJ_OPENIF 都答 C0000024。
7. 查链接指到哪：
   - 给了「实际多长」：要放得下目标和结尾的 0，放进去的也带 0；实际多长是目标加 2 个字节；
   - 没给「实际多长」：放得下目标就行，不放 0；
   - 放不下答 C0000023：Length 和放的地方都不动，给了实际多长照样写；
   - 句柄坏的答 C0000008，不是链接答 C0000024，没有查询权限答 C0000022。

## 决定
1. 新的对象类型「链接」（`base/crates/nt/src/link.rs`），记着指到哪。`NtQuerySymbolicLinkObject` 照第 7 条答。
   通用权限换成链接的权限参照 Wine 的 server/symlink.c（GENERIC_READ 能查，这一条问过；别的三种没问过）。
2. 名字空间走名字时，中间某段是链接就跟过去，最后一段按第 4、5 条。
   - 链接一个指一个，最多跟 32 次，一圈圈指回来的答 C000003A（没问过）。
   - 打开已有的对象一点权限都不要答 C0000022，按第 4 条和 `NtOpenFile/no_access` 定，对所有类型都这样（目录、section 没问过）。
3. 底座一开始摆好：
   - `\Sessions`、`\Sessions\BNOLINKS`、`\Sessions\0`、`\Sessions\1`、`\Sessions\1\BaseNamedObjects`；
   - 第 1 条的 7 个链接；
   - 程序只能在两个 BaseNamedObjects 里建东西。
4. **会话号是 1**（`base_nt::names::SESSION`），写进 PEB（64 位在 0x2c0，位置照 Wine 的 include/winternl.h）。
   - 文档说会话 0 只给服务用，标准答案机上程序也不在会话 0。
   - kernelbase 照它找到 `\Sessions\1\BaseNamedObjects`；`ProcessIdToSessionId` 问自己时读的也是它。
   - 测试宿主跑单题时的会话目录跟着改，另有测试看两边一致。

## 验证
- 单题：arm64 17 个测试都过；x86_64 经钉死的 k6 ntdll.dll 的入口跑，`NtOpenSymbolicLinkObject` 这组全对。
  经链接打开目录、建事件的那几道记在 `NtOpenDirectoryObject/`、`NtCreateEvent/` 名下，在这组里比，原来那两组跳过它们。
- 故意改坏 8 处全抓住：
  - 不跟链接、打开链接本身也跟过去；
  - 不管给没给实际多长都放 0、放不下时不写实际多长；
  - 权限 0 也让打开、没有查询权限也让查；
  - 打开链接分大小写、没有会话 0 的目录。
- 整卷：答到第 1194 道，**1173 道对上**，21 道对不上：
  - 上一轮那 12 道全对上了；
  - 新问的 40 道全对；
  - 以前没答出来的 `NtOpenSection/read_handle_cannot_map_write` 也答了，答对。
- `scripts/check-base.sh`：240 通过、0 失败、28 忽略（多的 2 个是「会话目录两边一致」在 arm64、x86_64 上各跑一次）。

## 后果
- 程序经 kernel32 带名字建事件、section、打开它们，现在都走得通（`Local\`、`Global\`、不带前缀的）。
- 单题 33 / 39 → **34 / 40**（多了 `NtOpenSymbolicLinkObject`）；整卷对上 1120 → **1173** 道，对不上 33 → 21 道。
- 剩下 21 道：写文件 11 道（控制台句柄）、内存 4 道、进程号 2 道、结束进程 1 道，还有查卷、查属性、查系统各 1 道。

## 还没做
- 程序自己建链接（`NtCreateSymbolicLinkObject`），`\GLOBAL??`、`\??` 这些盘符链接（底座现在另走 `dos.rs`）。
- 32 位程序的 UNICODE_STRING 排法（底座现在只跑 64 位）。
- `NtQueryInformationProcess` 的会话那一类（问别的进程的会话号）。
