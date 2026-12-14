# 0169：底座建事件（NtCreateEvent）：先出题让真 Windows 答，名字照 section 那一套

- 状态：已采用（x86_64 上经钉死的 k6 ntdll.dll 的入口单题全对，2026-12-13）
- 日期：2026-12-13
- 关联：ADR 0147（名字空间）、ADR 0168（整卷走到哪）、ADR 0123（记分）

## 背景
ADR 0168 以后，整卷探针经底座答到第 208 道、180 道对上。对不上的大多是探针自己准备题目时要用的调用，底座还没做。
最根本的是建事件：`new_handle` 用 CreateEventW，背后是 `NtCreateEvent`。NtClose 那几道、很多题的准备动作都拿它当「随便一个句柄」。
建不出来，后面的题拿到的就是坏句柄（C0000008）。

答案机里原来没有 `NtCreateEvent` 的题。

## 量出来的（第二十一批 20 道，运行 49102232751）
题在 `tools/nt-answers/q_event.h`，单题和整卷共用。单题从 891 道到 911 道，和整卷一样。题共 1008 道（32 位 1006 道）。
两台服务器 64 位、32 位都一样。

- 类型：0（手动重置）、1（自动重置）都能建；2、-1 是 C000000D。开始时给 2 也算触发了。
- 一点权限都不要（access 是 0）也能建。句柄放不了：C0000005。
- OBJECT_ATTRIBUTES：没有名字的照常建；长度不对是 C000000D，32 位也不清句柄。
- 带名字的，和 NtCreateSection 一样（ADR 0147）：
  - 重名 C0000035，只差大小写也算重名（给了 OBJ_CASE_INSENSITIVE）；
  - 给了 OBJ_OPENIF 打开原来的，答 **40000000**（OBJECT_NAME_EXISTS）。这时新给的类型、开始时触发没有都不管，
    看到的是原来那个已经触发的；
  - 和 section 重名 C0000024；上一级没有 C000003A；建在 `\KnownDlls` 里 C0000022。
- 失败时 64 位句柄不动，32 位多数清成 0（和 NtOpenFile 一样）。

## 决定
1. `base_nt::Event` 多记一样：是不是自动重置（`Event::new(auto_reset, set)`）。等待还没做，先记着，等到时复原要用。
2. `NtCreateEvent`（`calls.rs` 的 `create_event`）的先后顺序：
   - 读名字；
   - 查类型；
   - 查句柄放不放得下；
   - 建好以后，没名字的直接放进句柄表，有名字的交给 `Names::insert`（和 section 共用，ADR 0147 的规矩都在那里）。
3. 开始时触发没有只看低 8 位（参数是 BOOLEAN），不是 0 就算触发。
4. 权限：GENERIC_ALL 换成 EVENT_ALL_ACCESS（文档「Generic Access Rights」：全部权限）。
   别的通用权限对到哪几样，文档「Synchronization Object Security and Access Rights」没写，题里也看不出来，照原样留着。
   要等有了 `NtQueryObject` 再问。

## 验证
- arm64 预演：这 20 道全对。
- **x86_64 上经钉死的 k6 ntdll.dll 的入口单题全对。** `NtCreateEvent` 是第 29 种有题的调用，记分牌单题 22 / 28 → 23 / 29。
- 故意改坏 4 处都抓住：
  - 类型 2 也收；
  - 开始时触发没有看整个 64 位（高位是乱的）；
  - 不查句柄放不放得下；
  - OBJ_OPENIF 时答 0。
- `scripts/check-base.sh`：221 通过、0 失败、27 忽略。

## 后果
- 整卷（用带改动的 ntdll.dll）：还是答到第 208 道，**对上的从 180 道到 187 道**，对不上的从 28 道到 21 道。
  NtClose 那几道的准备有了句柄。
- 还对不上的 21 道：
  - 要复制句柄（`NtDuplicateObject`，`weaker_handle`）：进程句柄那一串，约 11 道；
  - 要读文件（`NtReadFile`，`file_text`）：看文件内容的 6 道；
  - 要查对象（`NtQueryObject`，SetHandleInformation 先查）：保护句柄那 2 道；
  - 还有几道单题对、整卷不对的（`NtProtectVirtualMemory/zero_size` 这类），等整卷能跑完再看。

  还是卡在开管道（`NtCreateNamedPipeFile`）。
- **底座给程序的进程号是 0**（真 Windows 不给普通程序这个号）。探针的临时文件夹因此总叫 `keainie-answers-0`。
  被停掉的那次没删掉，下一次就建不了，要先删 `$TMPDIR/keainie-base/drive_c/windows/keainie-answers-0`。（2026-12-13 起 C: 盘在 `~/.keainie/base/drive_c`，ADR 0215「后来」）
  进程号要照真 Windows 给一个不是 0、每次不一样的，记进下一步。
